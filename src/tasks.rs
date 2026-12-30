//! Persisted local reminders only. Scheduling is an explicit UI action; the
//! model cannot add background desktop actions, commands or network requests.
use crate::memory::{db, now, safe_text, Store, R};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
const TASK_LIMIT: usize = 128;
const HISTORY_LIMIT: usize = 128;
const CLAIM_LEASE: i64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Running,
    Completed,
    Cancelled,
}
impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
    fn parse(s: &str) -> rusqlite::Result<Self> {
        match s {
            "pending" => Ok(Self::Pending),
            "running" => Ok(Self::Running),
            "completed" => Ok(Self::Completed),
            "cancelled" => Ok(Self::Cancelled),
            _ => Err(rusqlite::Error::InvalidQuery),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub label: String,
    pub due_at: i64,
    pub state: TaskState,
    pub created_at: i64,
    pub claimed_at: Option<i64>,
}
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        label: r.get(1)?,
        due_at: r.get(2)?,
        state: TaskState::parse(&r.get::<_, String>(3)?)?,
        created_at: r.get(4)?,
        claimed_at: r.get(5)?,
    })
}
fn prune(tx: &rusqlite::Transaction<'_>) -> R<()> {
    db(tx.execute("DELETE FROM tasks WHERE id IN (SELECT id FROM tasks WHERE state IN ('completed','cancelled') ORDER BY finished_at DESC,id DESC LIMIT -1 OFFSET ?1)",[HISTORY_LIMIT as i64]))?;
    Ok(())
}
impl Store {
    pub fn schedule_reminder(&mut self, label: &str, due_at: i64) -> R<i64> {
        if !safe_text(label, 512) || due_at <= 0 {
            return Err("Recordatorio vacío, sensible o fecha no válida");
        }
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Err("Activa primero la memoria para programar recordatorios locales");
        }
        let count: i64 = db(tx.query_row(
            "SELECT count(*) FROM tasks WHERE state IN ('pending','running')",
            [],
            |r| r.get(0),
        ))?;
        if count >= TASK_LIMIT as i64 {
            return Err("Hay demasiados recordatorios pendientes");
        }
        db(tx.execute(
            "INSERT INTO tasks(label,due_at,state,created_at) VALUES(?1,?2,'pending',?3)",
            params![label.trim(), due_at, now()],
        ))?;
        let id = tx.last_insert_rowid();
        db(tx.commit())?;
        Ok(id)
    }
    pub fn tasks(&self) -> R<Vec<Task>> {
        let mut s=db(self.conn.prepare("SELECT id,label,due_at,state,created_at,claimed_at FROM tasks ORDER BY CASE WHEN state IN ('pending','running') THEN 0 ELSE 1 END,due_at,id LIMIT ?1"))?;
        let rows = db(s.query_map([(TASK_LIMIT + HISTORY_LIMIT) as i64], row))?;
        db(rows.collect())
    }
    pub fn cancel_task(&mut self, id: i64) -> R<bool> {
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        let changed=db(tx.execute("UPDATE tasks SET state='cancelled',claimed_at=NULL,finished_at=?1 WHERE id=?2 AND state IN ('pending','running')",params![now(),id]))?==1;
        prune(&tx)?;
        db(tx.commit())?;
        Ok(changed)
    }
    pub fn delete_task(&mut self, id: i64) -> R<bool> {
        Ok(db(self.conn.execute(
            "DELETE FROM tasks WHERE id=?1 AND state IN ('completed','cancelled')",
            [id],
        ))? == 1)
    }
    // Claim exactly one task across processes. Call only when UI can surface
    // the reminder. A persisted claim is not evidence of user delivery.
    pub fn claim_due(&mut self, now: i64) -> R<Option<Task>> {
        if now <= 0 {
            return Err("Fecha de recordatorio no válida");
        }
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Ok(None);
        }
        let t:Option<Task>=db(tx.query_row("SELECT id,label,due_at,state,created_at,claimed_at FROM tasks WHERE state='pending' AND due_at<=?1 ORDER BY due_at,id LIMIT 1",[now],row).optional())?;
        let Some(mut task) = t else {
            return Ok(None);
        };
        let changed = db(tx.execute(
            "UPDATE tasks SET state='running',claimed_at=?1 WHERE id=?2 AND state='pending'",
            params![now, task.id],
        ))?;
        if changed != 1 {
            return Err("El recordatorio ya no está disponible");
        }
        task.state = TaskState::Running;
        task.claimed_at = Some(now);
        db(tx.commit())?;
        Ok(Some(task))
    }
    // Complete only the matching claim, not a canceled or reissued claim.
    pub fn complete_task(&mut self, id: i64, claimed_at: i64, now: i64) -> R<bool> {
        if claimed_at <= 0 || now < claimed_at {
            return Err("Fecha de recordatorio no válida");
        }
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Ok(false);
        }
        let changed=db(tx.execute("UPDATE tasks SET state='completed',claimed_at=NULL,finished_at=?1 WHERE id=?2 AND state='running' AND claimed_at=?3",params![now,id,claimed_at]))?==1;
        prune(&tx)?;
        db(tx.commit())?;
        Ok(changed)
    }
    // On crash between notification and completion, delivery is at least once:
    // expire the durable lease after five minutes and surface the reminder again.
    pub fn recover_tasks(&mut self, now: i64) -> R<usize> {
        if now <= 0 {
            return Err("Fecha de recordatorio no válida");
        }
        let tx = db(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate))?;
        if !Self::enabled_on(&tx)? {
            return Ok(0);
        }
        let count=db(tx.execute("UPDATE tasks SET state='pending',claimed_at=NULL WHERE state='running' AND claimed_at<=?1",[now.saturating_sub(CLAIM_LEASE)]))?;
        db(tx.commit())?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::tests::Temp;
    #[test]
    fn durable_order_claim_cancel_and_disable() {
        let tmp = Temp::new();
        let mut a = tmp.open();
        assert!(a.schedule_reminder("revisar Karu", 200).is_err());
        a.set_enabled(true).unwrap();
        let later = a.schedule_reminder("revisar más tarde", 200).unwrap();
        let first = a.schedule_reminder("revisar primero", 100).unwrap();
        assert!(a.claim_due(99).unwrap().is_none());
        drop(a);
        let mut a = tmp.open();
        let mut b = tmp.open();
        let claim = a.claim_due(100).unwrap().unwrap();
        assert_eq!(claim.id, first);
        assert_eq!(claim.state, TaskState::Running);
        assert!(b.claim_due(100).unwrap().is_none());
        assert!(!b.complete_task(first, 99, 100).unwrap());
        assert!(a.complete_task(first, 100, 101).unwrap());
        assert!(!a.complete_task(first, 100, 101).unwrap());
        b.set_enabled(false).unwrap();
        assert!(a.claim_due(300).unwrap().is_none());
        assert!(a.cancel_task(later).unwrap());
        assert!(!a.cancel_task(later).unwrap());
        assert!(a.delete_task(later).unwrap());
        assert_eq!(a.tasks().unwrap()[0].state, TaskState::Completed);
    }
    #[test]
    fn expired_claim_recovers_after_reopen_without_stale_completion() {
        let tmp = Temp::new();
        let mut a = tmp.open();
        a.set_enabled(true).unwrap();
        let id = a.schedule_reminder("recuperar", 100).unwrap();
        assert_eq!(a.claim_due(101).unwrap().unwrap().id, id);
        drop(a);
        let mut a = tmp.open();
        assert_eq!(a.recover_tasks(101 + CLAIM_LEASE - 1).unwrap(), 0);
        assert_eq!(a.recover_tasks(101 + CLAIM_LEASE).unwrap(), 1);
        let new_time = 101 + CLAIM_LEASE;
        assert_eq!(a.claim_due(new_time).unwrap().unwrap().id, id);
        assert!(!a.complete_task(id, 101, new_time).unwrap());
        assert!(a.cancel_task(id).unwrap());
        assert!(!a.complete_task(id, new_time, new_time + 1).unwrap());
    }
    #[test]
    fn capacity_and_clear_all() {
        let tmp = Temp::new();
        let mut a = tmp.open();
        a.set_enabled(true).unwrap();
        for i in 0..TASK_LIMIT {
            a.schedule_reminder(&format!("recordatorio {i}"), 1)
                .unwrap();
        }
        assert!(a.schedule_reminder("extra", 1).is_err());
        let t = a.claim_due(2).unwrap().unwrap();
        assert!(a.complete_task(t.id, 2, 2).unwrap());
        assert!(a.schedule_reminder("siguiente", 1).is_ok());
        assert_eq!(a.tasks().unwrap().len(), TASK_LIMIT + 1);
        a.clear_all().unwrap();
        drop(a);
        let mut a = tmp.open();
        assert!(a.tasks().unwrap().is_empty());
        assert!(!a.enabled().unwrap());
        assert!(a.claim_due(i64::MAX).unwrap().is_none());
    }
    #[test]
    fn two_concurrent_connections_cannot_claim_same_reminder() {
        let tmp = Temp::new();
        let mut s = tmp.open();
        s.set_enabled(true).unwrap();
        s.schedule_reminder("único", 1).unwrap();
        drop(s);
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                let mut s = tmp.open();
                barrier.wait();
                s.claim_due(2).unwrap().is_some()
            });
            let second = scope.spawn(|| {
                let mut s = tmp.open();
                barrier.wait();
                s.claim_due(2).unwrap().is_some()
            });
            assert_ne!(first.join().unwrap(), second.join().unwrap());
        });
    }
}
