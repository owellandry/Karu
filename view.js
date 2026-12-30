const $ = s => document.querySelector(s)
const {exports:core} = new WebAssembly.Instance(new WebAssembly.Module(
  Uint8Array.from(atob(BLOOD), c=>c.charCodeAt(0))))
core.__wasm_call_ctors?.()
function classify(task){
  const bytes = new TextEncoder().encode(task.toLowerCase().trim().replace(/\s+/g,' '))
  const ptr = core.blood_alloc(bytes.length,16)
  if(!ptr) throw Error('Sin memoria')
  try {
    new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes)
    return core.route(ptr,bytes.length)
  } finally {core.blood_free(ptr,bytes.length)}
}
let state=0, task='', timer, dictation
const input=$('input')
for(let n=0;n<13;n++){
  const bar=document.createElement('i')
  bar.style.animationDelay=-Math.sin(n*3.7)+'s'
  $('#wave').append(bar)
}
function change(event){
  const next=core.transition(state,event)
  if(next===state)return
  clearTimeout(timer)
  clearInterval(dictation)
  state=next
  $('main').hidden=state===0
  $('#open').hidden=state!==0
  $('#hide').hidden=state===0
  $('#hide').innerHTML='<kbd>Esc</kbd> '+(['','Ocultar','Cancelar','Detener','Volver','Volver'][state])
  $('form').hidden=$('#choices').hidden=state!==1
  $('#status').hidden=state===1
  $('#wave').hidden=state!==2
  $('#status .mark').classList.toggle('spin',state===3)
  if(state===1){input.focus();return}
  if(!state)return
  const heading=$('strong'), detail=$('small'), btn=$('#action')
  if(state===2){
    heading.textContent='Escuchando · Demo'
    detail.textContent='…'
    btn.textContent='Cancelar'
    let n=0
    task='Abre Chrome'
    dictation=setInterval(()=>{detail.textContent=task.slice(0,++n)},105)
    timer=setTimeout(()=>change(3),2100)
  }else if(state===3){
    heading.textContent='Preparando la acción…'
    detail.textContent=task
    btn.textContent='Detener'
    timer=setTimeout(()=>change(4),1800)
  }else{
    const id=state===5?0:classify(task)
    heading.textContent=state===5?'Tarea cancelada': ['Fuera de la demo','Chrome abierto','Notas abiertas','Equipo silenciado'][id]
    detail.textContent=state===5?'No se realizó ninguna acción.':id?'Simulación completada en este navegador.':'Prueba uno de los tres comandos sugeridos.'
    btn.textContent='Volver'
  }
}
function submit(value){
  if(!value.trim()){input.focus();return}
  task=value.trim()
  input.value=''
  change(3)
}
function back(){change(state===1?0:state===2||state===3?5:6)}
$('form').onsubmit=e=>{e.preventDefault();submit(input.value)}
$('#mic').onclick=()=>change(2)
$('#action').onclick=$('#hide').onclick=back
$('#open').onclick=$('.brand').onclick=()=>change(1)
$('#choices').onclick=e=>{const b=e.target.closest('button');if(b)submit(b.textContent)}
onkeydown=e=>{
  if(e.key==='Escape'&&!e.repeat)back()
  if(e.ctrlKey&&e.code==='Space'){e.preventDefault();change(1)}
}
function paint(){
  const canvas=$('canvas'),ctx=canvas.getContext('2d')
  const w=canvas.width=innerWidth,h=canvas.height=innerHeight
  const night=document.body.classList.contains('dark')
  let seed=123
  const rand=()=>((seed=seed*16807%2147483647)/2147483647)
  const sky=ctx.createLinearGradient(0,0,0,h*.85)
  const colors=night?['#090f29','#202d60','#514988','#987397']:['#284777','#628cc1','#f7a796','#ffdbac']
  colors.forEach((c,n)=>sky.addColorStop([0,.45,.86,1][n],c))
  ctx.fillStyle=sky;ctx.fillRect(0,0,w,h)
  for(let i=0;i<(night?800:110);i++){
    ctx.fillStyle='rgba(255,255,255,'+rand()*.65+')'
    ctx.fillRect(rand()*w,rand()*h*.54,1.4,1.4)
  }
  ctx.shadowColor='#ffebbd';ctx.shadowBlur=25
  ctx.fillStyle='#fff6de';ctx.beginPath();ctx.arc(.76*w,.228*h,Math.min(w,h)*.028,0,7);ctx.fill();ctx.shadowBlur=0
  const ridges=night?['#454780','#3b3971','#282d5c','#1b2147','#111635','#090f25']:['#a58ca4','#7e7fa6','#4b6591','#30577b','#193e5c','#0c243d']
  ridges.forEach((color,k)=>{
    ctx.beginPath();ctx.moveTo(0,h)
    for(let x=0;x<=w;x++){
      let u=x/w
      let y=.7+k*.053-Math.pow(Math.abs(u-.52)*2,1.6)*.18+.052*Math.sin(u*7+k*1.5)
      for(let n=1;n<8;n++)y+=.032*Math.sin(u*11*2**n+k*88+n)/(2**(n*.85))
      ctx.lineTo(x,y*h-rand()*(k>3?5:1))
    }
    ctx.lineTo(w,h);ctx.fillStyle=color;ctx.fill()
  })
  const pixels=ctx.getImageData(0,0,w,h)
  for(let n=0;n<pixels.data.length;n+=4){
    let d=rand()*7-3.5
    for(let j=0;j<3;j++)pixels.data[n+j]+=d
  }
  ctx.putImageData(pixels,0,0)
}
$('#theme').onclick=()=>{document.body.classList.toggle('dark');paint()}
onresize=paint
paint()
change(1)
