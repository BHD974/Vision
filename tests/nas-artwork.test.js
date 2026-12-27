const test = require('node:test');
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {join} = require('node:path');

test('Application and NAS PNG dimensions, alpha channel and metadata policy', () => {
  for (const [file,size,color] of [['logo',1024,6], ['service-logos/synology',500,6], ['service-logos/truenas',500,2], ['service-logos/unraid',360,6]]) {
    const data = readFileSync(join(__dirname, '../src', file + '.png'));
    assert.equal(data.readUInt32BE(16), size);
    assert.equal(data.readUInt32BE(20), size);
    assert.equal(data[25], color);
    let offset = 8;
    const chunks = [];
    while (offset < data.length) {
      const tag = data.toString('latin1', offset + 4, offset + 8);
      assert.ok(['IHDR', 'pHYs', 'IDAT', 'IEND'].includes(tag), file + ': unexpected chunk');
      chunks.push(tag);
      offset += data.readUInt32BE(offset) + 12;
    }
    assert.equal(offset, data.length);
    assert.equal(chunks[0], 'IHDR');
    assert.ok(chunks.includes('IDAT'));
    assert.equal(chunks.at(-1), 'IEND');
  }
});
