// bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
const $=id=>document.getElementById(id)
const el=(tag,text='')=>Object.assign(document.createElement(tag),{textContent:text})
const seconds=ms=>(ms/1000).toFixed(3)+' s'
async function show(){
  const run=await (await fetch('/live/run.json')).json()
  const {events}=run
  const steps=run.den.split('  step ').slice(1)
  const starts=events.flatMap((e,i)=>e[2]==='session_started'?[i]:[])
  const tones=['var(--blue)','var(--purple)','var(--mint)']
  const seats=[],ticks=[]
  let session=-1,timer
  function pause(){
    clearInterval(timer)
    timer=null
    $('play').textContent='▶ Play'
  }
  function jump(i){pause();seek(i)}
  function seek(i){
    const [ms,seq,kind,note]=events[i]
    const s=starts.findLastIndex(n=>n<=i)
    $('cursor').value=i
    $('when').textContent=(i+1)+' / '+events.length+' · '+seconds(ms)
    $('event').textContent=(seq===null?'Transient':'#'+seq)+'  '+kind+(note?'\n'+note:'')
    if(s!==session){
      session=s
      document.body.style.setProperty('--tone',tones[s])
      seats.forEach((b,j)=>b.setAttribute('aria-pressed',s===j))
      $('profile').textContent=events[starts[s]+1][3]+' · Executor'
      $('prompt').textContent=steps[s].match(/prompt "(.+)"/)[1]
      $('check').textContent=steps[s].match(/check "(.+)"/)[1]
      $('log').textContent=run.output[s].join('\n')
      $('trace').replaceChildren(...ticks.slice(starts[s],starts[s+1]))
      $('command').textContent=run.commands[s]
    }
    for(const b of $('trace').children)b.setAttribute('aria-pressed',b===ticks[i])
    if(i===events.length-1)pause()
  }
  starts.forEach((start,s)=>{
    const end=(starts[s+1]??events.length)-1
    const b=el('button',steps[s].split(' ')[0])
    b.style.setProperty('--tone',tones[s])
    b.append(el('small',seconds(events[end][0]-events[start][0])))
    b.onclick=()=>jump(start)
    seats.push(b)
    $('seats').append(b)
  })
  events.forEach(([ms,seq,type],i)=>{
    const b=el('button')
    b.title=(i+1)+' · '+seconds(ms)+' · '+type
    b.setAttribute('aria-label',b.title)
    if(seq===null)b.dataset.status=''
    b.onclick=()=>jump(i)
    ticks.push(b)
  })
  function detail(label,text){
    const d=el('details'),pre=el('pre',text)
    d.append(el('summary',label),pre)
    $('calls').append(d)
    return pre
  }
  detail('Selected session commands','').id='command'
  const labels=['Create the profiles','Dispatch an ACP prompt','Check the image digest','Configure virtual USB','Capture the first frame']
  run.python.forEach((code,i)=>detail('Python · '+labels[i],code))
  run.serial.forEach((log,i)=>{
    const name=i?'UEFI':'BIOS',file='/live/'+name.toLowerCase()+'.png'
    const f=el('figure'),a=el('a'),img=el('img')
    img.src=a.href=file
    img.alt=name+' boot of the Singularity desktop'
    a.append(img)
    f.append(el('strong',name+' · '+seconds(Number(log.match(/\[\s*([\d.]+)\] .*frame presented/)[1])*1000)),a,el('pre',log))
    $('guests').append(f)
  })
  $('cursor').max=events.length-1
  $('cursor').oninput=e=>jump(+e.target.value)
  $('play').onclick=()=>{
    if(timer)return pause()
    if(+$('cursor').value===events.length-1)seek(0)
    $('play').textContent='Ⅱ Pause'
    timer=setInterval(()=>seek(+$('cursor').value+1),450)
  }
  document.addEventListener('den-open',pause)
  seek(0)
  $('play').disabled=false
}
show().catch(()=>{$('when').textContent='Trace unavailable. Reload to try again.'})
