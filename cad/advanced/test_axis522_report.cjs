// Exercise the portable HTML without a network or a browser dependency.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const vm = require('node:vm')
const dir = path.join(__dirname, '../../reports/axis522')
const text = fs.readFileSync(path.join(dir, 'index.html'), 'utf8')
const src = text.match(/<script>([\s\S]+?)<\/script>/)[1]
const payload = text.match(/id="dataset" type="application\/json">([\s\S]+?)<\/script>/)[1]
assert(!text.includes('__DATA__'))
const record = JSON.parse(fs.readFileSync(path.join(dir, 'summary.json')))
const nodes = Object.fromEntries(Array.from(text.matchAll(/ id="(\w+)"/g), m => [m[1], {}]))
nodes.dataset.textContent = payload
const doc = {
  getElementById: id => nodes[id],
  querySelectorAll: () => []
}
let timer
const ctx = vm.createContext({document:doc, setInterval:fn=>{timer=fn;return 1},clearInterval:()=>{timer=null}})
vm.runInContext(src, ctx)
const count = () => (nodes.list.innerHTML.match(/data-open=/g)||[]).length
assert.equal(count(),11)
assert.equal(record.cases.length,count())
for (let i=0; i<4; i++) {
  vm.runInContext('table('+i+')',ctx)
  assert.equal(count(),[11,1,5,6][i])
}
for (const row of record.cases) {
  vm.runInContext("choose('"+row.key+"')",ctx)
  assert(nodes.notes.innerHTML.includes(row.name))
  assert(nodes.notes.innerHTML.includes(row.ok?'综合抽检达标':'待复核'))
  assert(!/NaN|undefined/.test(nodes.notes.innerHTML+nodes.limits.textContent))
  assert(nodes.notes.innerHTML.includes('主网格超差列的三维复核'))
  nodes.old.onclick()
  assert.equal(nodes.part.src.slice(22),fs.readFileSync(path.join(dir,'../axis521',row.key+'.png')).toString('base64'))
  nodes.now.onclick()
  assert(nodes.part.src.startsWith('data:image/png;base64,'))
  assert.equal(nodes.part.src.slice(22),fs.readFileSync(path.join(dir,row.key+'.png')).toString('base64'))
}
for (const btn of ['deckZ','allZ']){
  nodes[btn].onclick()
  assert(!/NaN|undefined|Infinity/.test(nodes.zones.innerHTML+nodes.deckInfo.textContent+nodes.feedInfo.textContent))
  assert.equal(nodes.zones.innerHTML.match(/<i style/g).length,16)
}
assert.equal(nodes.study.innerHTML.match(/采用/g).length,4)
for(let i=0;i<16;i++){
  nodes.slice.oninput({target:{value:String(i)}})
  assert(!/NaN|Infinity|undefined/.test(nodes.priorCut.innerHTML+nodes.actualCut.innerHTML))
  assert(nodes.actualCut.innerHTML.includes('<svg'))
}
assert(nodes.clearance.textContent.includes('未通过 0 段'))
assert(nodes.decision.textContent.includes('3 个仍有过量余料'))
assert.equal(nodes.hero.src.slice(22),fs.readFileSync(path.join(dir,'impeller.png')).toString('base64'))
assert(nodes.limitsTable.innerHTML.includes('公差内'))
nodes.showHub.onclick()
for(let i=0;i<9;i++){
  nodes.seek.oninput({target:{value:String(i)}})
  assert.equal(nodes.machine.src.slice(22),fs.readFileSync(path.join(dir,'joint-'+i+'.png')).toString('base64'))
  assert.equal(nodes.contact.src.slice(22),fs.readFileSync(path.join(dir,'tip-'+i+'.png')).toString('base64'))
  assert.equal(nodes.timeline.textContent.split('L').pop(),String(record.joint.frames[i].line))
}
nodes.showBowl.onclick()
nodes.play.onclick()
for (let i=0;i<9;i++) {
  if (i) timer()
  assert.equal(nodes.seek.value,i)
  for (const [id,stem] of [['machine','rotary'],['contact','contact']]) {
    assert.equal(nodes[id].src.slice(22),fs.readFileSync(path.join(dir,stem+'-'+i+'.png')).toString('base64'))
  }
  assert.equal(nodes.timeline.textContent.split('L').pop(),String(record.frames[i].line))
  assert(!/NaN|undefined/.test(nodes.axis.innerHTML+nodes.stock.textContent))
}
assert.equal(timer,null)
nodes.seek.oninput({target:{value:'3'}})
assert.equal(nodes.seek.value,3)
console.log('OK: 11 pairs of final workpieces, 4 filters, 9 synchronized pairs and scrubbing')
