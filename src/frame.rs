use base64::Engine;
pub fn dimensions(w: i32, hgt: i32) -> Result<(i32, i32), &'static str> {
    if w <= 0 || hgt <= 0 || i64::from(w) * i64::from(hgt) > 10_000_000 || w > 8192 || hgt > 8192 {
        return Err("Reduce la ventana");
    }
    let scale = (1280. / w as f64).min(900. / hgt as f64).min(1.);
    let (a, b) = (
        ((w as f64 * scale) as i32).max(1),
        ((hgt as f64 * scale) as i32).max(1),
    );
    Ok((a, b))
}
pub fn encode(pixels: &[u8], w: i32, hgt: i32) -> Result<(String, (u32, u32)), &'static str> {
    let (a, b) = dimensions(w, hgt)?;
    if pixels.len() != (w * hgt * 4) as usize {
        return Err("Captura incompleta");
    }
    let mut rgb = Vec::with_capacity((a * b * 3) as usize);
    for y in 0..b {
        for x in 0..a {
            let offset = ((y * hgt / b * w + x * w / a) * 4) as usize;
            rgb.extend_from_slice(&[pixels[offset + 2], pixels[offset + 1], pixels[offset]]);
        }
    }
    if rgb.iter().all(|&b| b == 0) {
        return Err("No se pudo capturar la ventana");
    }
    let mut jpg = vec![];
    jpeg_encoder::Encoder::new(&mut jpg, 75)
        .encode(&rgb, a as _, b as _, jpeg_encoder::ColorType::Rgb)
        .map_err(|_| "JPEG no válido")?;
    Ok((
        format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(jpg)
        ),
        (a as _, b as _),
    ))
}
/// Synthetic protocol round for offline frame/memory stress: no HTTP calls.
pub fn mock_frame_round(
    c: &mut crate::brain::Conversation,
    index: usize,
    image: &str,
) -> Result<Vec<u8>, &'static str> {
    use serde_json::json;
    let id = format!("mock-{index}");
    let raw=serde_json::to_vec(&json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant","content":null,"tool_calls":[{"id":id,"type":"function","function":{"name":"inspect_ui","arguments":"{\"window_id\":\"win-1\"}"}}]}}]})).map_err(|_|"Solicitud sintética no válida")?;
    c.receive(&raw)?;
    c.tool_result(
        &id,
        json!({"ok":true,"controls":vec!["b".repeat(70);120]}),
        Some(image),
    )?;
    c.request()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds() {
        assert!(dimensions(8192, 8192).is_err());
        assert!(dimensions(0, 32).is_err());
        assert!(encode(&[0; 3], 1, 1).is_err());
        assert!(encode(&[0; 4], 1, 1).is_err());
    }
    #[test]
    fn repeated_frames() {
        let pixels: Vec<u8> = (0..40_000_000u32)
            .map(|i| i.wrapping_mul(2654435761).rotate_left(i % 13) as u8)
            .collect();
        let mut conversation =
            crate::brain::Conversation::new("prueba", crate::brain::MODEL, true).unwrap();
        for n in 0..crate::brain::STEPS {
            let (data, size) = encode(&pixels, 4000, 2500).unwrap();
            assert_eq!(size, (1280, 800));
            assert!(data.starts_with("data:image/jpeg;base64,/9j/"));
            let body = mock_frame_round(&mut conversation, n, &data).unwrap();
            assert!(body.len() <= crate::brain::REQUEST_LIMIT);
        }
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
            let mut stats = PROCESS_MEMORY_COUNTERS::default();
            assert_ne!(
                GetProcessMemoryInfo(
                    GetCurrentProcess(),
                    &mut stats,
                    size_of::<PROCESS_MEMORY_COUNTERS>() as _
                ),
                0
            );
            println!("Peak working set {} bytes", stats.PeakWorkingSetSize);
            assert!(stats.PeakWorkingSetSize < 300_000_000);
        }
    }
}
