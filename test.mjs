import {readFileSync} from "node:fs";
import {strict as assert} from "node:assert";
import vm from "node:vm";
const program = readFileSync("core.js","utf8")+readFileSync("view.js","utf8").split("let state=")[0];
const {classify,core}=vm.runInNewContext(program+";({classify,core})",{atob,TextEncoder});
for(const [phrase,id] of [["Abre Chrome",1],["abre  notas",2],["Silencia el equipo",3],["abre Chrome en incógnito",0],["no abras Chrome",0]])
  assert.equal(classify(phrase),id);
const run = events=>events.reduce(core.transition,0);
assert.equal(run([1,2,3,4]),4);
assert.equal(run([1,3,5,4]),5);
assert.equal(run([1,0]),0);
console.log("Karu · 8 checks passed");
