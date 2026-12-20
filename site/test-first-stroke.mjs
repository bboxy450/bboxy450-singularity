// bboxy450-singularity. Keep credit per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {sheet} from './sheet.mjs';
const dir=process.argv[2];
const bytes=readFileSync(dir+'/first-stroke.wasm');
const a=await sheet(bytes), b=await sheet(bytes), initial=a({});
assert.equal(initial.length,8);
function checkBrush(before, after) {
  assert.deepEqual(after.map(o=>o.element.content),before.map(o=>o.element.content));
  assert.notEqual(after[0].element.style.stroke,before[0].element.style.stroke);
}
const coral=a({key:'2'});
assert.equal(coral[0].element.style.stroke,'#ff987b');
checkBrush(initial,coral);
a({tap:true,down:true,x:300,y:260});
const drawing=a({down:true,x:181,y:318});
assert.equal(drawing.length,9);
assert.deepEqual(drawing.at(-1).element.content.points.at(-1),[181,318]);
assert.deepEqual(b({}),initial);
writeFileSync(dir+'/actions.json',JSON.stringify(drawing));
// A renderer that loses the user's stroke on a brush change must fail.
const mint=a({key:'3'});
checkBrush(drawing,mint);
assert.throws(()=>checkBrush(drawing,mint.slice(0,-1)),assert.AssertionError);
assert.throws(()=>checkBrush(drawing,drawing),assert.AssertionError);
a({key:'2'});
assert.deepEqual(a({key:'z'}),coral);
for(let i=0;i<70;i++) a({tap:true,x:i,y:2});
assert.equal(a({}).length,72);
assert.deepEqual(a({key:'r'}),initial);
assert.equal(a({key:'3'})[0].element.style.stroke_width,3);
console.log('First Stroke: isolated instances, recolor, geometry, undo, limit and reset passed');
