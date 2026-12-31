// bboxy450 Singularity · Keep credit attached https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// A read-only outline of the published records. Never execute a Den expression.
(() => {
  const {parts={},edges=[],fileHistory,showRelations}=document.currentScript.atlas||{}
  const dialog = document.createElement('dialog')
  dialog.setAttribute('aria-label','Den file viewer')
  dialog.style.cssText='padding:0;border:0;width:min(1100px,96vw);height:min(810px,94dvh);max-width:96vw;max-height:94dvh;overflow:hidden;background:#124aff;margin:auto'
  const host=document.createElement('div')
  dialog.append(host)
  const root=host.attachShadow({mode:'open'})
  root.innerHTML=`<style>
*{box-sizing:border-box}
:host{display:block;height:100%;color:#fff;--ink:#124aff;font:15px/1.45 Helvetica Neue,Helvetica,Arial,sans-serif;text-align:left;letter-spacing:normal;text-transform:none}
.viewer{display:flex;height:100%;flex-direction:column}
button,a{font:inherit;cursor:pointer;color:inherit;text-decoration:none}
button{padding:8px 12px;background:none;border:0}
button:disabled{opacity:.45}
button:focus-visible,a:focus-visible{outline:3px double currentColor;outline-offset:2px}
.bar{flex:none;display:flex;align-items:center;padding:12px 20px;gap:18px;background:#fff;color:var(--ink);font:13px ui-monospace,monospace}
#name{margin-right:auto;overflow-wrap:anywhere}
.switch{display:flex;border:1px solid}
.switch button[aria-pressed=true]{background:var(--ink);color:white}
#close{font:28px/1 Arial;padding:4px}
#save:hover,#back:hover{text-decoration:underline}
#page{flex:1;min-height:0;display:grid;grid-template-columns:minmax(0,1.8fr) minmax(280px,1fr)}
#field,#inspect,#code{overflow:auto;overscroll-behavior:contain;scrollbar-width:thin}
#field{background:radial-gradient(#ffffff38 .8px,transparent 1px) 0 0/16px 16px;padding:28px}
#intro{text-align:center;margin:0 auto 24px;max-width:520px}
h1,h2,p{margin:0;overflow-wrap:anywhere}
h1,h2{letter-spacing:-.055em;line-height:1.04;font-size:clamp(32px,5vw,62px)}
p{margin-top:10px}
#map{position:relative;display:grid;gap:36px;padding-bottom:8px}
svg{position:absolute;inset:0;width:100%;height:100%;pointer-events:none;fill:none}
.layer{display:flex;gap:12px;justify-content:center;flex-wrap:wrap}
.tile{position:relative;display:grid;flex:1 1 144px;min-width:0;max-width:220px;text-align:left;padding:11px 15px;border:1px solid var(--tone);border-left:5px solid var(--tone);background:#0b34be;color:var(--tone);box-shadow:0 5px 0 #00197755}
.tile:hover{background:#092791}
.tile[aria-pressed=true]{color:#061c74;background:var(--tone)}
.tile strong{font-size:19px;letter-spacing:-.04em;overflow-wrap:anywhere;line-height:1.15}
.tile span{display:block;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;max-width:100%;min-width:0;font-size:13px;margin-top:5px}
.tile small,small,b{display:block;font:12px/1.5 ui-monospace,monospace}
#field.spatial{padding:0}
.spatial #intro{position:absolute;clip-path:inset(100%);width:1px;height:1px;overflow:hidden}
.spatial #map:not(:empty){padding:24px 12px}
#tools{display:flex;justify-content:center;flex-wrap:wrap;background:#092fbc;font-size:14px}
#tools button{padding:8px}
#tools button:hover,#mark[aria-pressed=true]{background:#c9ff60;color:#061651}
#canvas:has(+ #map:not(:empty)){height:84%}
#space{position:relative;overflow:clip;touch-action:none;cursor:grab;user-select:none;flex:1}
#space:active{cursor:grabbing}
#canvas{display:flex;flex-direction:column;height:100%}
#world{position:absolute;left:50%;top:50%;transform-origin:0 0}
#world svg{overflow:visible;width:1px;height:1px}
.bubble{position:absolute;width:156px;height:156px;border-radius:50%;border:2px solid var(--tone);background:#092fbc;color:var(--tone);padding:18px;overflow-wrap:anywhere;line-height:1.12}
.bubble strong{display:-webkit-box;-webkit-line-clamp:5;-webkit-box-orient:vertical;overflow:hidden}
.bubble[aria-pressed=true]{background:#c9ff60;color:#061651;border-color:white}
.bubble.related{border-width:4px}
.bubble.marked{box-shadow:0 0 0 5px #124aff,0 0 0 9px #efb9ff}
.bubble:is(:focus-visible,:hover){outline:3px solid white;outline-offset:3px}
@media(prefers-reduced-motion:no-preference){
.bubble{transition:background .16s,color .16s;animation:appear .18s ease-out}
@keyframes appear{from{opacity:0;scale:.85}}
}
#inspect{min-width:0;padding:30px;color:#10277a;background:#f4f6ff}
h2{font-size:32px;margin:10px 0 20px}
b{color:var(--ink);margin-top:20px;border-top:1px solid #b9c9ff;padding-top:8px}
#inspect p{margin-top:5px;white-space:pre-wrap;overflow-wrap:anywhere}
#inspect p a{text-decoration:underline;color:var(--ink)}
.link{display:block;text-align:left;padding:10px 0;color:var(--ink);overflow-wrap:anywhere;text-decoration:underline}
pre{white-space:pre-wrap;overflow-wrap:anywhere;font:14px/1.65 ui-monospace,monospace}
#code{flex:1;background:#061651;color:#ecf7ff;margin:0;padding:24px;tab-size:2}
[hidden]{display:none!important}
@media(max-width:730px){
.bar{gap:10px;padding:8px 12px;flex-wrap:wrap;font-size:12px}
#name{max-width:55vw}.switch{order:5;width:100%}.switch button{flex:1}
#back{padding:0}
#page{grid-template-columns:100%;grid-template-rows:57% 43%}
#field,#inspect,#code{padding:16px}#intro{margin-bottom:16px;font-size:14px}
#tools{font-size:12px}#tools button{padding:8px 5px}
#map{gap:25px}.layer{gap:8px}.tile{flex-basis:108px;padding:7px 9px}.tile strong{font-size:16px}
h2{font-size:25px;margin:4px 0 10px}b{margin-top:10px}
}
@media(max-height:490px){#intro{display:none}.bar{padding:4px 10px}#field,#inspect{padding:10px}#page{grid-template-columns:55% 45%;grid-template-rows:100%}}
.ledger{display:grid;gap:4px;max-width:620px;margin:auto;grid-template-columns:100%}
.legend,.file,.track{display:flex;align-items:center}
.legend{gap:7px;flex-wrap:wrap;font:11px ui-monospace,monospace;padding-bottom:10px}
.legend strong{margin-right:auto}
.file{display:grid;grid-template-columns:minmax(0,1fr) 4ch 4ch;gap:6px;text-align:left;background:#092fbc;color:white;font:13px/1.4 ui-monospace,monospace;padding:8px;overflow-wrap:anywhere}
.file:hover,.file[aria-pressed=true]{background:#061651;box-shadow:inset 4px 0 #c9ff60}
.track{background:#ffffff21;grid-row:2;grid-column:1/-1;height:4px}
.track i{background:#82edff;height:100%}.track i+i{background:#c9ff60}
.legend span{background:#092fbc;padding:3px}
.legend span,.file span:nth-child(3){color:#82edff;text-align:right}
.legend span:last-child,.file span:last-child{color:#c9ff60;text-align:right}
.ledger input{min-width:0;padding:10px;border:1px solid #b9c9ff;font:16px Helvetica,Arial,sans-serif;color:#061651}
#inspect code,.status{display:inline-block;margin:6px 4px 0 0;padding:3px 6px;background:#dfe8ff;font:13px/1.45 ui-monospace,monospace;overflow-wrap:anywhere;max-width:100%}
.status{background:#c9ff60;margin-bottom:6px}
details{margin-top:14px;overflow-wrap:anywhere}summary{cursor:pointer;color:var(--ink)}
</style>`+
    '<div class="viewer"><div class="bar"><button id="back" hidden>← Back</button><strong id="name"></strong>'+
    '<div class="switch"><button id="graph">Graph</button><button id="source">Source</button></div>'+
    '<a id="save" download>Download ↓</a><button id="close" aria-label="Close viewer">×</button></div>'+
    '<div id="page"><div id="field"><div id="intro"></div>'+
    '<div id="canvas" hidden><div id="tools"><button id="home">Root</button><button id="fit">Fit</button>'+
    '<button id="minus" aria-label="Zoom out">−</button><button id="plus" aria-label="Zoom in">+</button>'+
    '<button id="mark">Highlight</button><button id="clear">Clear</button><button id="collapse">Collapse</button></div>'+
    '<div id="space" tabindex="0" aria-label="Pan with arrow keys, zoom with plus or minus"><div id="world"></div></div></div><div id="map"></div></div>'+
    '<section id="inspect" aria-label="Selected node"></section></div><pre id="code" hidden></pre></div>'
  const $=id=>root.getElementById(id)
  const node=(tag,text,cls='')=>Object.assign(document.createElement(tag),{textContent:text,className:cls})
  const words=s=>Array.from(s.matchAll(/"(?:\\.|[^"\\])*"/g),m=>{
    try{return JSON.parse(m[0])}catch{return m[0].slice(1,-1)}
  })
  const palette=['#c9ff60','#82edff','#ffce7a','#efb9ff','#fff']
  // Read only the outer declarations. Quoted text, including embedded Rust ledgers,
  // stays text. The Source view always shows the unmodified file.
  function outline(source,url){
    const lines=source.split(/\r?\n/)
    const start=lines.findIndex(l=>/^[a-z]+\s+\S+\s*\{/.test(l))
    if(start<0)return
    const [kind,name]=lines[start].trim().split(/\s+/)
    const fields=[],blocks=[]
    const indent=lines.slice(start+1).find(l=>/^\s+\w/.test(l))?.match(/^\s+/)[0]
    if(!indent)return
    for(let i=start+1;i<lines.length;i++){
      if(!lines[i].startsWith(indent)||!/^\w/.test(lines[i].slice(indent.length)))continue
      const row=lines[i].trim(), key=row.split(/\s/)[0]
      let end=i+1
      while(end<lines.length && /^\s/.test(lines[end]) && !/^\w/.test(lines[end].slice(indent.length)))end++
      const raw=lines.slice(i,end).join('\n').trim()
      const value=row.slice(key.length).trim(), label=words(value)[0]||value
      if(['step','subscribe','event'].includes(key)&&row.endsWith('{')){
        const props=raw.split('\n').slice(1,-1).map(l=>{
          const [key,value]=l.trim().split(/\s+/)
          const vals=words(l)
          if(key==='feed'&&value&&!vals.length)vals.push(value)
          return [key,vals]
        })
        const get=k=>props.filter(([a])=>a===k).flatMap(([,b])=>b)
        blocks.push({key,label:value.split(' ')[0],raw,props,
          parents:[...get('needs').concat(get('feed')).map(s=>s.split('.')[0]),...get('on')],trigger:get('trigger'),
          hint:get('profile')[0]||get('when')[0]||get('run')[0]||get('fields').join(', ')})
      }else{
        fields.push({key,label,raw,hint:key==='on'?value.split('{')[0]:'',parents:[]})
      }
      i=end-1
    }
    for(const step of blocks)for(const target of step.trigger){
      blocks.find(b=>b.label===target)?.parents.push(step.label)
    }
    const title=fields.find(f=>f.key==='title')
    const purpose=fields.find(f=>f.key==='intent')||fields.find(f=>f.key==='goal')||title
    const refs=fields.filter(f=>['link','include','ward','servitor'].includes(f.key)&&!/^include\s+infer"/.test(f.raw))
    const items=blocks.length?blocks:fields.filter(f=>f!==title&&f!==purpose&&!refs.includes(f)).map(f=>({...f}))
    const filename=url.pathname.split('/').pop()
    const heading={key:kind,label:parts[filename.slice(0,-4)]?filename:title?.label||name,parents:[]}
    if(!blocks.length){
      for(const f of items){
        const symbol=f.raw.split(/\s+/)[1]?.split('(')[0]
        if(['event','on','invariant','scenario'].includes(f.key))f.label=f.key==='scenario'?f.label:symbol
        if(f.key==='on')f.parents=[items.find(v=>v.key==='event'&&v.label===symbol)].filter(Boolean)
        if(!['event','on','invariant','scenario'].includes(f.key)){
          f.hint=f.label
          f.label=f.key
        }
      }
    }
    for(const item of items){
      if(blocks.length)item.parents=item.parents.map(id=>items.find(v=>v.label===id)).filter(Boolean)
      if(!item.parents.length)item.parents=[heading]
    }
    return {heading,purpose:purpose?.label,items,refs,fields}
  }

  let request,redraw=()=>{}
  function mode(graph){
    $('page').hidden=!graph
    $('code').hidden=graph
    $('graph').setAttribute('aria-pressed',graph)
    $('source').setAttribute('aria-pressed',!graph)
    $('name').textContent=graph?$('intro').firstChild.textContent:$('save').download
    if(graph)redraw()
  }
  // Read the pinned atlas ledger from the record itself, including offline copies.
  function component(prop,panel){
    const lines=prop('body')?.split('\n')
    if(!lines?.[0].startsWith('Source https://github.com/bboxy450/')||lines[3]!=='Coverage and limits')return false
    const base=lines[0].slice(7).match(/^(https:\/\/github\.com\/bboxy450\/[\w-]+\/blob\/)([a-f0-9]{40})\/(.*)$/)
    const ledger=lines.findIndex(l=>l.startsWith('Rust source ledger ['))
    if(!base||ledger<6)return false
    const deps=Object.entries(JSON.parse(lines[2])), coverage=JSON.parse(lines[4])
    const contracts=lines.slice(6,ledger).filter(Boolean).map(JSON.parse)
    const files=lines.slice(ledger+1).filter(Boolean).map(JSON.parse)
    const overview=node('div',''), pinned=node('details',''), map=node('div','','ledger')
    pinned.append(node('summary','Pinned source · '+files.length+' files'))
    overview.append(node('b','Coverage and limits'))
    if(!coverage.length)overview.append(node('p','No coverage entry in this snapshot.'))
    for(const c of coverage){
      overview.append(node('strong',c.status.replaceAll('-',' '),'status'),node('p',c.scope))
      group('Models',c.models)
    }
    group('Contracts',contracts.map(c=>c.title||c.name))
    const roles=new Map()
    for(const [name,uses] of deps)for(const use of uses){
      const role=use.split(' ').pop()
      if(!roles.has(role))roles.set(role,[])
      const target=use.slice(0,-role.length).trim()
      roles.get(role).push(target?name+' · '+target:name)
    }
    for(const [role,rows] of roles)group(role,rows)
    overview.append(pinned)
    source(base[3],true)
    const detail=node('div','')
    pinned.append(detail,map)
    panel.append(overview)
    function source(path,tree,target=pinned){
      const a=node('a',(path||'Repository')+' ↗','link')
      a.href=(tree?base[1].replace('/blob/','/tree/'):base[1])+base[2]+'/'+path
      a.target='_blank'
      a.rel='noopener'
      target.append(a,node('small','Revision '+base[2].slice(0,10)))
    }
    function group(label,rows,target=overview){
      if(!rows.length)return
      const d=node('details','')
      d.append(node('summary',label+' · '+rows.length))
      for(const row of rows)d.append(node('p',row))
      target.append(d)
    }
    const rows=[]
    function select(i){
      rows.forEach((b,j)=>b.setAttribute('aria-pressed',i===j))
      detail.replaceChildren()
      const [path,hash,notes,names,tests,entries]=files[i]
      detail.append(node('h2',path.split('/').pop()))
      detail.append(node('p',notes||prop('intent')||'Purpose unavailable'))
      fileHistory?.(detail,entries)
      source(path,false,detail)
      for(const [label,list] of [['Public names',names],['Test examples',tests]]){
        detail.append(node('b',label+' · '+list.length))
        for(const name of list)detail.append(node('code',name))
      }
      group('SHA-256',[hash],detail)
      detail.scrollIntoView({block:'nearest'})
    }
    const total=j=>files.reduce((n,f)=>n+f[j].length,0)
    const key=node('div','','legend')
    key.append(node('strong',files.length+' files'),node('span',total(3)+' public names'),node('span',total(4)+' tests'))
    map.append(key)
    if(files.length>10){
      const filter=node('input','')
      filter.placeholder='Find a file, symbol or test'
      filter.setAttribute('aria-label',filter.placeholder)
      filter.oninput=()=>rows.forEach((b,i)=>b.hidden=![files[i][0],...files[i][3],...files[i][4]].join(' ').toLowerCase().includes(filter.value.trim().toLowerCase()))
      map.append(filter)
    }
    const peak=Math.max(1,...files.map(f=>f[3].length+f[4].length))
    files.forEach(([path,,,names,tests],i)=>{
      const b=node('button','','file')
      const short=base[3]&&path.startsWith(base[3]+'/')?path.slice(base[3].length+1):path
      const track=node('span','','track')
      for(const list of [names,tests]){
        const bar=node('i','')
        bar.style.width=100*list.length/peak+'%'
        track.append(bar)
      }
      b.append(node('span',short),track,node('span',names.length),node('span',tests.length))
      b.setAttribute('aria-label',short+', '+names.length+' public names, '+tests.length+' test examples')
      b.onclick=()=>select(i)
      rows.push(b)
      map.append(b)
    })
    return true
  }

  function draw({heading,purpose='Purpose unavailable',items,fields},spatial,relations){
    const prop=k=>fields.find(f=>f.key===k)?.label
    const field=$('field'), map=$('map'), panel=$('inspect')
    $('intro').replaceChildren(node('h1',heading.label))
    field.scrollTop=0
    const overview=node('div','')
    overview.append(node('h2','Purpose'),node('p',purpose))
    const constraint=prop('constraint')
    if(constraint)overview.append(node('b','Design constraint'),node('p',constraint))
    try{
      if(component(prop,overview))items=[]
    }catch{ /* Unknown ledger format. Keep the ordinary record readable. */ }
    showRelations?.(overview,relations)
    if(spatial&&!items.length){
      map.replaceChildren()
      panel.replaceChildren(overview)
      panel.scrollTop=0
      redraw=()=>{}
      mode(true)
      return
    }
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
    svg.setAttribute('aria-hidden','true')
    map.replaceChildren(svg)
    const all=[heading,...items]
    function select(item){
      for(const b of all)b.button.setAttribute('aria-pressed',item===b)
      if(item===heading)panel.replaceChildren(overview)
      else{
        panel.replaceChildren(node('small',item.key+'  /  '+(all.indexOf(item)+1)+' of '+all.length),node('h2',item.label))
        if(item.props){
          for(const [k,vals] of item.props)panel.append(node('b',k),node('p',vals.join(', ')))
        }else if(item.key==='body')panel.append(node('p',item.hint))
        else panel.append(node('pre',item.raw))
      }
      panel.scrollTop=0
      redraw()
    }
    // Layer by dependency depth. Independent declarations share a row.
    const pending=new Set(all)
    while(pending.size){
      let layer=Array.from(pending).filter(n=>n.parents.every(p=>!pending.has(p)))
      if(!layer.length)layer=Array.from(pending)
      const row=node('div','','layer')
      map.append(row)
      for(const n of layer){
        pending.delete(n)
        const b=n.button=node('button','','tile')
        b.style.setProperty('--tone',palette[all.indexOf(n)%palette.length])
        b.append(node('small',n.key),node('strong',n.label))
        if(n===heading)b.title=purpose
        if(n.hint)b.append(node('span',n.hint.slice(0,100)))
        b.onclick=()=>select(n)
        row.append(b)
      }
    }
    redraw=()=>{
      if(!map.clientWidth)return
      svg.replaceChildren()
      function connect(d,hot){
        const path=document.createElementNS(svg.namespaceURI,'path')
        path.setAttribute('d',d)
        path.setAttribute('stroke',hot?'#c9ff60':'#abc7ff')
        path.setAttribute('stroke-width',hot?2.5:1.4)
        svg.append(path)
      }
      for(const n of items)for(const p of n.parents){
        const a=p.button,b=n.button
        const x=a.offsetLeft+a.offsetWidth/2,y=a.offsetTop+a.offsetHeight
        const u=b.offsetLeft+b.offsetWidth/2,v=b.offsetTop
        const hot=[a,b].some(c=>c.getAttribute('aria-pressed')==='true')
        connect('M'+x+' '+y+' C'+x+' '+(y+24)+' '+u+' '+(v-24)+' '+u+' '+v,hot)
      }
    }
    select(heading)
    mode(true)
  }

  function explore(url,data,text,signal){
    const key=url.pathname.split('/').pop().slice(0,-4)
    const spatial=data.refs.length>0||edges.some(([,to])=>to===key)
    $('canvas').hidden=!spatial
    $('field').classList.toggle('spatial',spatial)
    if(!spatial)return draw(data,false)
    const space=$('space'),world=$('world'),panel=$('inspect')
    const nodes=new Map(),history=[],pointers=new Map()
    const directory=new URL('.',url).href
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
    world.replaceChildren(svg)
    let selected,pending,visible,connections,restore
    let x=0,y=0,z=1

    function move(){
      world.style.transform='translate('+x+'px,'+y+'px) scale('+z+')'
    }
    function center(n,scale=z){
      z=scale
      x=-n.x*z
      y=-n.y*z
      move()
    }
    function zoom(factor,u=0,v=0){
      const scale=Math.max(.02,Math.min(3,z*factor))
      x=u+(x-u)*scale/z
      y=v+(y-v)*scale/z
      z=scale
      move()
    }
    $('plus').onclick=()=>zoom(1.25)
    $('minus').onclick=()=>zoom(.8)
    $('fit').onclick=()=>{
      const xs=[...visible].map(n=>n.x),ys=[...visible].map(n=>n.y)
      const l=Math.min(...xs),r=Math.max(...xs),t=Math.min(...ys),b=Math.max(...ys)
      center({x:(l+r)/2,y:(t+b)/2},Math.min(1,space.clientWidth/(r-l+196),space.clientHeight/(b-t+196)))
    }
    space.onwheel=e=>{
      e.preventDefault()
      const box=space.getBoundingClientRect()
      zoom(Math.exp(-e.deltaY*.002),e.clientX-box.left-box.width/2,e.clientY-box.top-box.height/2)
    }
    space.onkeydown=e=>{
      if(e.key==='+'||e.key==='=')zoom(1.25)
      else if(e.key==='-')zoom(.8)
      else if(e.key==='ArrowUp')y+=60
      else if(e.key==='ArrowDown')y-=60
      else if(e.key==='ArrowLeft')x+=60
      else if(e.key==='ArrowRight')x-=60
      else return
      e.preventDefault()
      move()
    }
    let dragged=false
    space.onpointerdown=e=>{
      if(e.button!==0)return
      dragged=pointers.size>0
      e.target.setPointerCapture(e.pointerId)
      pointers.set(e.pointerId,e)
    }
    space.onpointermove=e=>{
      const prev=pointers.get(e.pointerId)
      if(!prev||prev.clientX===e.clientX&&prev.clientY===e.clientY)return
      pointers.set(e.pointerId,e)
      const other=[...pointers.values()].find(p=>p!==e)
      if(other){
        const distance=p=>Math.hypot(p.clientX-other.clientX,p.clientY-other.clientY)
        const box=space.getBoundingClientRect()
        if(distance(prev))zoom(distance(e)/distance(prev),
          (prev.clientX+other.clientX-box.width)/2-box.left,
          (prev.clientY+other.clientY-box.height)/2-box.top)
      }else{
        x+=e.clientX-prev.clientX
        y+=e.clientY-prev.clientY
        move()
      }
      dragged=true
    }
    space.onlostpointercapture=space.onpointerup=space.onpointercancel=e=>pointers.delete(e.pointerId)
    // Allocate only new positions. Every ring leaves room for the highlight halo.
    function place(parent){
      if(!parent)return {x:0,y:0}
      for(let ring=1;;ring++){
        for(let i=0;i<6*ring;i++){
          const angle=(i+(ring-1)*.37)*Math.PI/(3*ring)
          const x=parent.x+204*ring*Math.cos(angle),y=parent.y+204*ring*Math.sin(angle)
          if([...nodes.values()].every(n=>Math.hypot(x-n.x,y-n.y)>=184))return {x,y}
        }
      }
    }
    function record(target,label,parent){
      const id=target?.href||parent.url.href+'#'+label
      if(nodes.has(id))return nodes.get(id)
      const key=target?.pathname.split('/').pop().slice(0,-4)
      const part=target&&new URL('.',target).href===directory?parts[key]:null
      const b=node('button','','bubble')
      const title=node('strong',part?key+'.den':key||label)
      const relation=node('small','')
      const n={...place(parent),url:target,key,part,b,title,relation,hint:part?.purpose||part?.summary}
      nodes.set(id,n)
      b.append(relation,title)
      b.style.left=n.x-78+'px'
      b.style.top=n.y-78+'px'
      b.title=n.hint||title.textContent
      b.onpointerenter=e=>{if(e.pointerType==='mouse')emphasize(n)}
      b.onpointerleave=()=>emphasize(root.activeElement===b?n:selected)
      b.onfocus=()=>{
        if(b.matches(':focus-visible')&&(Math.abs(n.x*z+x)+78*z>space.clientWidth/2||Math.abs(n.y*z+y)+78*z>space.clientHeight/2))center(n)
        emphasize(n)
        if(n===selected)return
        restore=[...panel.childNodes]
        const h=node('h2',title.textContent),p=node('p',n.hint||'Purpose unavailable')
        panel.replaceChildren(h,p)
        panel.scrollTop=0
        if(!target)p.textContent='Unresolved reference'
        else if(!n.hint)load(n).then(()=>{
          h.textContent=title.textContent
          p.textContent=n.hint||'Purpose unavailable'
        }).catch(()=>{p.textContent='Could not open this record.'})
      }
      b.onblur=()=>{
        if(restore)panel.replaceChildren(...restore)
        restore=null
        emphasize(selected)
      }
      b.onclick=e=>{if(!dragged||!e.detail)choose(n)}
      world.append(b)
      return n
    }
    function populate(n,data,text){
      Object.assign(n,{data,text,hint:data.purpose})
      n.title.textContent=data.heading.label
      n.b.title=data.purpose||data.heading.label
    }
    async function load(n){
      if(n.data)return
      if(!n.loading)n.loading=read(n.url,signal).then(source=>{
        const parsed=outline(source,n.url)
        if(!parsed)throw Error()
        populate(n,parsed,source)
      }).finally(()=>{n.loading=null})
      return n.loading
    }
    function expand(n){
      n.expanded=true
      if(n.links)return
      n.links=[]
      function link(label,kind,inbound){
        const target=/^[\w./-]+\.den$/.test(label)&&!label.startsWith('//')?new URL(label,n.url):null
        const peer=record(target,label,n)
        n.links.push({peer,from:inbound?peer:n,to:inbound?n:peer,kind})
      }
      if(n.part?.relations){
        for(const {to,mode} of n.part.relations){
          if(/^[\w-]+\.den$/.test(to)&&Object.hasOwn(parts,to.slice(0,-4)))link(to,mode==='link'?'depends on':mode,false)
        }
      }else for(const ref of n.data.refs)link(ref.label,ref.key==='link'&&parts[n.key]?'depends on':ref.key,false)
      if(new URL('.',n.url).href===directory){
        for(const [from,to,kind] of edges)if(to===n.key)link(from+'.den',kind,true)
      }
    }
    function emphasize(n){
      const related=new Set()
      for(const {from,to,path} of connections){
        const active=from===n||to===n
        if(active)related.add(from===n?to:from)
        path.setAttribute('stroke',active?palette[0]:'#abc7ff')
        path.setAttribute('stroke-width',active?3:1.5)
      }
      for(const v of visible)v.b.classList.toggle('related',related.has(v))
    }
    // Follow expanded adjacency from the root. A shared child survives until
    // its last path disappears, even if a detached branch contains a cycle.
    function render(){
      visible=new Set([first])
      connections=[]
      for(const n of visible)if(n.expanded)for(const edge of n.links){
        visible.add(edge.peer)
        if(!connections.some(e=>e.from===edge.from&&e.to===edge.to))connections.push(edge)
      }
      for(const n of nodes.values()){
        n.b.hidden=!visible.has(n)
        if(n.b.hidden)n.expanded=false
        n.b.setAttribute('aria-pressed',n===selected)
        n.relation.textContent=n===selected?n.data.heading.key:''
        n.b.style.setProperty('--tone',palette[1])
        n.b.classList.remove('incoming','outgoing')
      }
      svg.replaceChildren()
      for(const e of connections){
        const {from,to,kind}=e
        const path=e.path=document.createElementNS(svg.namespaceURI,'path')
        const angle=Math.atan2(to.y-from.y,to.x-from.x)
        const length=Math.hypot(to.x-from.x,to.y-from.y)-82
        path.setAttribute('transform','translate('+from.x+' '+from.y+') rotate('+angle*180/Math.PI+')')
        path.setAttribute('d',from===to?'M-45 -64 C-100 -150 100 -150 45 -64':'M78 0 H'+length+' m-10 -6 l10 6 -10 6')
        svg.append(path)
        if(from===selected||to===selected){
          const inbound=to===selected,peer=inbound?from:to
          peer.b.classList.add(inbound?'incoming':'outgoing')
          peer.b.style.setProperty('--tone',palette[inbound?2:1])
          peer.relation.textContent=peer.b.matches('.incoming.outgoing')?'↔ '+kind:inbound?kind+' →':'→ '+kind
        }
      }
      emphasize(selected)
      $('back').hidden=!history.length
      $('collapse').disabled=!selected.expanded||!selected.links.length
      $('mark').setAttribute('aria-pressed',selected.b.classList.contains('marked'))
    }
    async function choose(n,back=false){
      // A fresh ticket distinguishes A → B → A even when both visits share one fetch.
      const ticket=pending={}
      function notice(message){
        if(restore)panel.replaceChildren(...restore)
        restore=null
        panel.querySelector('.notice')?.remove()
        panel.prepend(node('p',message,'notice'))
        panel.scrollTop=0
      }
      if(!n.url){
        notice('Unresolved reference')
        return
      }
      try{await load(n)}catch{
        if(pending===ticket&&!signal.aborted&&dialog.open){
          notice('Could not open this record. Select it to retry.')
        }
        return
      }
      if(signal.aborted||ticket!==pending||!dialog.open)return
      restore=null
      if(selected&&selected!==n&&!back)history.push(selected)
      selected=n
      expand(n)
      render()
      $('save').href=n.url.href
      $('save').download=n.url.pathname.split('/').pop()
      $('code').textContent=n.text
      $('code').scrollTop=0
      draw(n.data,true,n.part?.relations)
      center(n,Math.min(1,space.clientWidth/470,space.clientHeight/350))
    }
    $('mark').onclick=()=> $('mark').setAttribute('aria-pressed',selected.b.classList.toggle('marked'))
    $('clear').onclick=()=>{
      for(const n of nodes.values())n.b.classList.remove('marked')
      $('mark').setAttribute('aria-pressed',false)
    }
    $('collapse').onclick=()=>{
      pending=null
      selected.expanded=false
      render()
      for(let i=history.length-1;i>=0;i--)if(!visible.has(history[i]))history.splice(i,1)
      $('back').hidden=!history.length
    }
    $('home').onclick=()=>choose(first)
    $('back').onclick=()=>{if(history.length)choose(history.pop(),true)}
    const first=record(url)
    populate(first,data,text)
    choose(first)
  }

  async function read(url,signal){
    const response=await fetch(url,{signal,redirect:'error',mode:'same-origin'})
    if(!response.ok||response.headers.get('content-type')?.includes('text/html'))throw Error()
    return response.text()
  }

  async function open(url){
    if(url.origin!==location.origin||!url.pathname.endsWith('.den'))return
    request?.abort()
    const controller=request=new AbortController()
    $('back').hidden=true
    $('name').textContent=url.pathname.split('/').pop()
    $('save').href=url.href
    $('save').download=$('name').textContent
    $('graph').disabled=true
    $('code').textContent='Opening '+$('name').textContent+'…'
    mode(false)
    if(!dialog.open){
      document.dispatchEvent(new Event('den-open'))
      document.body.append(dialog)
      dialog.showModal()
    }
    $('close').focus()
    try{
      const text=await read(url,controller.signal)
      if(controller!==request)return
      $('code').textContent=text
      $('code').scrollTop=0
      const data=outline(text,url)
      if(data){$('graph').disabled=false;explore(url,data,text,controller.signal)}
    }catch{
      if(controller===request)$('code').textContent='Could not open this record. Try the direct download.'
    }
  }
  new ResizeObserver(()=>redraw()).observe($('map'))
  $('close').onclick=()=>dialog.close()
  $('source').onclick=()=>mode(false)
  $('graph').onclick=()=>mode(true)
  dialog.onclose=()=>{
    if(dialog.open)return
    request?.abort()
    request=null
    dialog.remove()
    for(const id of ['world','inspect','map','code'])$(id).replaceChildren()
    for(const id of ['home','fit','minus','plus','mark','clear','collapse','back'])$(id).onclick=null
    for(const event of ['wheel','keydown','pointerdown','pointermove','pointerup','pointercancel','lostpointercapture'])$('space')['on'+event]=null
    redraw=()=>{}
  }
  dialog.onclick=e=>{if(e.target===dialog)dialog.close()}
  document.addEventListener('click',e=>{
    const a=e.target.closest('a[href]')
    if(!a||e.defaultPrevented||e.button||e.ctrlKey||e.metaKey||e.shiftKey||e.altKey)return
    const url=new URL(a.href)
    if(url.origin!==location.origin||!url.pathname.endsWith('.den'))return
    e.preventDefault()
    open(url)
  })
})()
