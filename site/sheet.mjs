// bboxy450-singularity • https://github.com/bboxy450/bboxy450-singularity
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Keep origin and credit per https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
export async function sheet(bytes) {
  let input = {}, paths;
  const decoder = new TextDecoder();
  const {instance} = await WebAssembly.instantiate(bytes, {bboxy:{
    input(ptr) {
      const buf = new DataView(instance.exports.memory.buffer, ptr, 32);
      buf.setFloat32(8,720,true); buf.setFloat32(12,420,true);
      buf.setFloat32(16,input.x||0,true); buf.setFloat32(20,input.y||0,true);
      buf.setUint32(24,+!!input.down,true); buf.setUint32(28,+!!input.tap,true);
    },
    key(code) {return input.key === String.fromCharCode(code);},
    send(ptr,len,start,size) {
      const mem=instance.exports.memory.buffer;
      if (decoder.decode(new Uint8Array(mem,ptr,len))!=='drawing') return -1;
      paths=JSON.parse(decoder.decode(new Uint8Array(mem,start,size)));
      return 0;
    },
    rect(){},sky(){}
  }});
  return event => {
    input=event;
    instance.exports.frame(0);
    if (event.key) {input={}; instance.exports.frame(0);}
    return paths;
  };
}
