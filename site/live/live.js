// bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
const $ = id => document.getElementById(id)
const el = (kind, text, cls='') => Object.assign(document.createElement(kind), {textContent:text, className:cls})
const sec = t => (t/1000).toFixed(3)
const colors = ['var(--blue)','var(--violet)','var(--mint)']
const names = ['Desktop','Image','Boot']
function firmware(i) {
  const fw = i ? 'uefi' : 'bios'
  $('shot').src = $('full').href = './'+fw+'.png'
  $('shot').alt = fw.toUpperCase()+' virtual USB boot showing Singularity under Cage'
  $('serial').textContent = run.serial[i]
  $('enlarge').textContent = fw.toUpperCase()+' · Open 1024 × 768 capture ↗'
  document.querySelectorAll('[data-fw]').forEach((b,n)=>b.setAttribute('aria-pressed',i===n))
}
let run, stage=0, tab=0, playing=false, time=0, previous=0, frame, current=-1
function render(){
  const box=$('view')
  box.replaceChildren()
  box.style.setProperty('--tone',colors[stage])
  box.scrollTop=0
  document.querySelectorAll('[data-tab]').forEach((b,i)=>b.setAttribute('aria-pressed',i===tab))
  Array.from($('jobs').children).forEach((b,i)=>b.setAttribute('aria-pressed',i===stage))
  function code(label,text,open=false){
    const d=el('details','')
    d.open=open
    d.append(el('summary',label),el('pre',text))
    box.append(d)
  }
  const job='live-'+names[stage].toLowerCase()
  if(tab===0){
    box.append(el('h3','$ make '+job),el('p',[
      'The Desktop profile cross-compiles Singularity for x86-64 Linux. It checks the ELF header and looks for wayland-client in the dependency tree.',
      'The Image profile sends the binary to the prepared Debian builder. SquashFS packs 19,272 files. GRUB adds both firmware entries.',
      'The Boot profile checks the digest, then boots the ISO twice. The kernel timestamps below belong to separate guests.'
    ][stage]))
    box.append(el('pre',run.output[stage].join('\n'),'result'))
    if(!stage)code('compile.sh · Build and check the binary',run.commands[0],true)
    if(stage===1){
      code('package.sh · Transfer and verify',run.commands[1])
      code('image.sh · Pack the live filesystem',run.commands[2],true)
    }
    if(stage===2){
      code('Makefile · Run both firmware checks',run.commands[3],true)
      code('verify_iso.py · Attach read-only USB',run.python[3])
    }
    code('runner.py · Dispatch '+job,run.python[1])
    code('make live-iso · Start the graph', 'python3 lab/live/runner.py\n\n'+run.python[0])
  }else if(tab===1){
    box.append(el('h3','python3 lab/live/runner.py'),el('p','The runner gives e-den three temporary ACP profiles. Each invokes one fixed Make target. The prompt identifies the task. No model chooses a shell command.'))
    code('main() · Write profiles and start e-den',run.python[0],stage===0)
    code('handle() · Run make '+job,run.python[1],stage===1)
    if(stage===2){
      code('hashlib · Check ISO bytes',run.python[2])
      code('QEMU · Select BIOS or UEFI',run.python[3])
      code('Popen · Watch serial and reject blank frames',run.python[4],true)
    }
  }else if(tab===2){
    box.append(el('h3',job+' · 22 events'),el('p','Seconds since the first session. Status updates have no sequence number.'))
    run.events.slice(22*stage,22*stage+22).forEach(([ms,seq,type,note],n)=>{
      const row=el('div','','event')
      row.id='e'+(stage*22+n)
      row.append(el('span',sec(ms)),el('span',seq?'#'+seq:'—'),el('b',type),el('span',note))
      box.append(row)
    })
  }else{
    const link=el('a','Explore Singularity.den ↗')
    link.href='./Singularity.den'
    box.append(link,el('pre',run.den))
  }
  document.querySelectorAll('#art use').forEach((d,i)=>d.classList.toggle('active',i===2-stage))
  current=-1
  mark()
}
function mark(){
  const index=run.events.findLastIndex(e=>e[0]<=time)
  const next=run.events[index+1]
  $('next').textContent=next?'Next in '+((next[0]-time)/1000).toFixed(1)+' s':'Run complete'
  if(index===current)return
  const [ms,seq,type,note]=run.events[index]
  $('ticker').style.setProperty('--tone',colors[stage])
  $('last').textContent=sec(ms)+' s · '+type+(note?' · '+note:'')
  $('e'+current)?.classList.remove('current')
  current=index
  const row=$('e'+current)
  if(row){
    row.classList.add('current')
    if(playing)$('view').scrollTop=row.offsetTop-$('view').offsetTop-95
  }
}
function seek(t){
  time=Math.min(t,+$('scrub').max)
  $('scrub').value=time
  $('clock').textContent=sec(time)+' s'
  const next=time>=run.events[44][0]?2:time>=run.events[22][0]?1:0
  if(next!==stage){stage=next;render()}
  $('pulse').textContent=names[stage]+'  /  '+(run.events.findLastIndex(e=>e[0]<=time)+1)+' of 66'
  mark()
}
function stop(){
  playing=false
  cancelAnimationFrame(frame)
  $('play').textContent=time>=+$('scrub').max?'▶ Replay':'▶ Play'
}
function tick(now){
  seek(time+(now-previous)*parseInt($('speed').value))
  previous=now
  if(time>=+$('scrub').max)stop()
  else frame=requestAnimationFrame(tick)
}
document.addEventListener('den-open',stop)
async function start(){
  run=await (await fetch('./run.json')).json()
  firmware(0)
  document.querySelectorAll('[data-fw]').forEach((b,i)=>b.onclick=()=>firmware(i))
  document.querySelectorAll('[data-tab]').forEach((b,i)=>b.onclick=()=>{tab=i;render()})
  names.forEach((name,i)=>{
    const from=run.events[i*22][0],to=run.events[i*22+21][0]
    const b=el('button','')
    b.style.setProperty('--tone',colors[i])
    b.append(el('b',name),el('small',sec(to-from)+' s'))
    b.onclick=()=>{seek(from);stop();if(tab===3){tab=0;render()}}
    $('jobs').append(b)
    const track=el('i','')
    track.style.flex=to-from
    track.style.setProperty('--tone',colors[i])
    $('activity').append(track)
  })
  $('scrub').oninput=e=>{seek(+e.target.value);stop()}
  $('play').onclick=()=>{
    if(playing)return stop()
    if(time>=+$('scrub').max)seek(0)
    playing=true
    $('play').textContent='Ⅱ Pause'
    previous=performance.now()
    frame=requestAnimationFrame(tick)
  }
  render()
  seek(0)
  stop()
}
start().catch(()=>{$('view').textContent='Run data unavailable. Reload the page to try again.'})
