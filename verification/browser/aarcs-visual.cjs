// SPDX-License-Identifier: GPL-3.0-only
// Read-only SDK fixture. Compare a real RAILX render with Canvas reference pixels.
module.exports = async ({ assert, evaluate }) => {
  const result = await evaluate(`(async()=>{
    const {createMap}=await import('/_sdk/index.js')
    const host=document.createElement('div')
    host.style.cssText='position:fixed;inset:0;width:400px;height:240px'
    document.body.append(host)
    const map=await createMap(host,{source:await (await fetch(document.querySelector('#download').href)).blob()})
    const doc=map.exportProject();const xy=doc.nodes[0].position;map.setCenter(xy,4)
    const results=[]
    for(const radius of [6,8]){
    if(radius===8){doc.nodes[0].styleParams={source0:radius};await map.load(new TextEncoder().encode(JSON.stringify(doc)));map.setCenter(xy,4)}
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
    const pos=map.project(xy)
    const scale=map.project([xy[0]+1,xy[1]])[0]-pos[0]
    await new Promise(r=>setTimeout(r,350));const canvas=map.element.shadowRoot.querySelector('.rail-map-scene')
    const ratio=canvas.width/canvas.clientWidth
    pos[0]=canvas.width/(2*ratio);pos[1]=canvas.height/(2*ratio)
    const ref=document.createElement('canvas')
    ref.width=canvas.width;ref.height=canvas.height
    const ctx=ref.getContext('2d')
    ctx.scale(ratio,ratio)
    ctx.beginPath();ctx.arc(...pos,radius*scale,0,7);ctx.fill()
    const actual=canvas.getContext('2d').getImageData(0,0,canvas.width,canvas.height).data
    const expected=ctx.getImageData(0,0,canvas.width,canvas.height).data
    let diff=0,area=0
    for(let i=0;i<actual.length;i+=4){
      const x=i/4%canvas.width,y=Math.floor(i/4/canvas.width)
      if(Math.hypot(x-pos[0]*ratio,y-pos[1]*ratio)>10*scale*ratio)continue
      const dark=actual[i+3]>127&&Math.max(actual[i],actual[i+1],actual[i+2])<64
      const inside=expected[i+3]>127
      if(inside)area++
      if(dark!==inside)diff++
    }
    results.push({radius,diff,area,scale})
    }
    map.destroy();host.remove()
    return results
  })()`)
  console.log('AARCS vs SDK pixels', result)
  for (const sample of result) assert.ok(sample.area > 100 && sample.diff / sample.area < 0.05)
}
