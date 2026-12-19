// Exercise all offline report selections with just the DOM methods the report uses.
const fs = require('node:fs')
const vm = require('node:vm')
const assert = require('node:assert/strict')
const path = require('node:path')
const base = path.join(__dirname, '../../reports', process.argv[2]||'axis515')
const html = fs.readFileSync(path.join(base, 'index.html'), 'utf8')
const record = JSON.parse(fs.readFileSync(path.join(base, 'summary.json')))
const script = html.match(/<script>([\s\S]+?)<\/script>/)[1]
assert(!html.includes('__DATA__'))
assert.equal(record.cases.length, 10)
const node = () => ({
  children: [], append(t) { this.children.push(t) },
  querySelector() { return {setAttribute(){}} }, scrollIntoView(){}
})
const keys = Object.fromEntries(Array.from(html.matchAll(/ id="(\w+)"/g), m=>[m[1],node()]))
const document = { getElementById:id=>keys[id], createElement:node }
vm.runInNewContext(script, {document, location:{hash:'#plate'}})
assert.equal(keys.name.textContent,record.cases.find(q=>q.key==='plate').title)
assert.equal(keys.rows.children.length, record.cases.length)
record.cases.forEach((q,i)=>{
  keys.rows.children[i].onclick()
  assert.equal(keys.name.textContent,q.title)
  assert.equal(keys.status.textContent,q.ok?'达标':'待复核')
  assert(!/undefined|NaN|\[object/.test(keys.dims.innerHTML+keys.extra.innerHTML+keys.numbers.innerHTML))
  if(record.version==='5.16.0'){
    assert.ok(q.previous)
    assert.equal(keys.compare.hidden,!q.changed)
    if(q.changed){
      keys.compare.onclick()
      assert.equal(keys.photo.src,'data:image/png;base64,'+fs.readFileSync(path.join(base,q.key+'-prior.png')).toString('base64'))
      assert.ok(keys.stamp.textContent.includes('5.15.0'))
      keys.compare.onclick()
      assert.ok(keys.stamp.textContent.includes('5.16.0'))
    }
    assert.equal(keys.extra.innerHTML.includes('对照 5.15.0'),true)
    assert.equal(keys.extra.innerHTML.includes('余量减少'),q.changed)
    assert.equal(keys.extra.innerHTML.includes('请复核刀具伸出'),q.flex_um>q.limit_um)
    assert.equal(q.stages.length,q.key==='impeller'?12:0)
    assert.equal(keys.extra.innerHTML.includes('键槽内角与翻面交接'),['gear','impeller','barrel'].includes(q.key))
  }
  assert.equal(keys.extra.innerHTML.includes('定位 STEP'), q.step_flags.length>0)
  assert.equal(keys.extra.innerHTML.includes('多方向补切记录'), q.stages.length>0)
  assert.equal(keys.extra.innerHTML.includes('摇臂局部复测'), q.key==='rocker')
  assert.equal(keys.extra.innerHTML.includes('R19 长臂外壁'), q.key==='rocker')
  assert.equal(keys.extra.innerHTML.includes('沿 STEP 法向复测异常区'), !q.ok)
  assert.equal(keys.photo.src, 'data:image/png;base64,'+fs.readFileSync(path.join(base,q.key+'.png')).toString('base64'))
  keys.next.onclick()
  assert.equal(keys.name.textContent,record.cases[(i+1)%10].title)
  keys.prev.onclick()
  assert.equal(keys.name.textContent,q.title)
})
console.log('10/10 report rows, links, images, offsets, step flags and navigation OK')
