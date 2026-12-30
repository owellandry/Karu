import {readFileSync, writeFileSync} from "node:fs";
import {execFileSync} from "node:child_process";
execFileSync("blood",["build","karu","--target","wasm32-unknown-unknown","--cdylib","-o","karu.wasm"],{stdio:"inherit"});
const code = readFileSync("karu.wasm").toString("base64");
writeFileSync("core.js", "const BLOOD='"+code+"'\n");
const page = readFileSync("index.html","utf8").replace(/<script src="(core|view).js"><\/script>/g,
 (_,name)=>"<script>"+readFileSync(name+".js","utf8")+"</script>");
writeFileSync("Karu-v1.html",page);
