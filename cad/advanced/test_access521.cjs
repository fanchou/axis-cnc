// Check all point selections against the FFI dataset in the offline page.
const fs=require('node:fs')
const path=require('node:path')
const vm=require('node:vm')
const assert=require('node:assert/strict')
const dir=path.join(__dirname,'../../reports/axis521')
const text=fs.readFileSync(path.join(dir,'access.html'),'utf8')
const nodes=Object.fromEntries(Array.from(text.matchAll(/ id="(\w+)"/g),m=>[m[1],{}]))
nodes.payload.textContent=text.match(/id="payload" type="application\/json">([\s\S]+?)<\/script>/)[1]
const record=JSON.parse(nodes.payload.textContent)
const summary=JSON.parse(fs.readFileSync(path.join(dir,'summary.json')))
assert.equal(summary.engine,record.engine)
assert.equal(summary.cases[0].hash,record.program)
assert.equal(record.records.length,10)
assert.equal(record.records.filter(r=>r.tools[8].free).length,5)
const ctx=vm.createContext({document:{getElementById:id=>nodes[id]}})
vm.runInContext(text.match(/<script>([\s\S]+?)<\/script>/)[1],ctx)
for(const [i,r] of record.records.entries()){
  vm.runInContext('choose('+i+')',ctx)
  assert.equal((nodes.plots.innerHTML.match(/data-pt=/g)||[]).length,2018)
  assert(!/NaN|undefined/.test(nodes.plots.innerHTML+nodes.position.textContent))
  assert(nodes.name.textContent.includes('点 '+r.point+' · 面 '+r.face))
  assert.equal(summary.cases[0].failures.find(p=>p[0]===r.point).at(-2),r.error_mm)
  for (const q of Object.values(r.tools)) {
    assert.equal(q.mask.length,1009)
    assert.equal((q.mask.match(/2/g)||[]).length,q.free)
    assert.equal((q.mask.match(/1/g)||[]).length,q.obstructed)
  }
}
console.log('OK: 10 STEP positions, two ball tools, 1009 orientations per tool')
