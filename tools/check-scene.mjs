// Usage: node tools/check-scene.mjs DIR
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, lstatSync } from 'node:fs';
import { join } from 'node:path';

const nonempty = value => typeof value === 'string' && value.trim().length > 0;

function check(dir) {
  assert(dir && process.argv.length === 3, 'Usage: node tools/check-scene.mjs DIR');
  function read(name) {
    const file = join(dir, name);
    assert(lstatSync(file).isFile(), `${name}: expected a regular file`);
    return readFileSync(file);
  }
  const manifest = JSON.parse(read('manifest.json').toString('utf8'));
  assert.equal(manifest.schema, 'palpa.scene.bundle/1');
  const { files } = manifest;
  assert(Array.isArray(files), 'manifest.files must be an array');
  const data = new Map();
  for (const { path, role, bytes, sha256 } of files) {
    assert(['scene.json', 'floor.svg'].includes(path), `Unexpected manifest path: ${path}`);
    assert(!data.has(path), `Duplicate manifest path: ${path}`);
    assert(nonempty(role), `${path}: missing role`);
    const buf = read(path);
    assert.equal(buf.length, bytes, `${path}: byte count mismatch`);
    assert.equal(createHash('sha256').update(buf).digest('hex'), sha256, `${path}: SHA-256 mismatch`);
    data.set(path, buf.toString('utf8'));
  }
  assert.equal(data.size, 2, 'Expected scene.json and floor.svg');
  const scene = JSON.parse(data.get('scene.json'));
  assert.equal(scene.schema, 'palpa.scene/1');
  assert.equal(scene.revision, manifest.revision);
  assert.equal(scene.source_sha256, manifest.source_sha256);
  assert.equal(scene.coordinates.length, 'mm');
  assert.equal(scene.coordinates.y, 'up');
  assert.deepEqual(manifest.svg_from_scene_mm, [1, 0, 0, -1, 0, 0]);
  const ids = new Set();
  const counts = {};
  for (const key of ['walls', 'openings', 'rooms']) {
    assert(Array.isArray(scene[key]), `Expected an array of ${key}`);
    counts[key] = scene[key].length;
    for (const { id } of scene[key]) {
      assert(nonempty(id), `${key}: invalid id`);
      assert(!ids.has(id), `Duplicate scene id: ${id}`);
      ids.add(id);
    }
  }
  const walls = new Set(scene.walls.map(w => w.id));
  const rooms = new Set(scene.rooms.map(r => r.id));
  for (const { id, host_wall_id, room_ids } of scene.openings) {
    assert(host_wall_id === null || walls.has(host_wall_id), `${id}: invalid host_wall_id`);
    assert(Array.isArray(room_ids), `${id}: expected room_ids array`);
    assert.equal(new Set(room_ids).size, room_ids.length, `${id}: duplicate room reference`);
    for (const room of room_ids) assert(rooms.has(room), `${id}: invalid room reference ${room}`);
  }

  // Inspect the generated SVG subset without requiring an XML package.
  const svg = data.get('floor.svg').replace(/<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>/g, '');
  assert(/<svg[\s>]/.test(svg), 'Missing SVG root');
  const svgIds = new Set();
  for (const [tag] of svg.matchAll(/<[a-zA-Z][\w:.-]*(?:"[^"]*"|'[^']*'|[^"'>])*>/g)) {
    for (const [, key, , value] of tag.matchAll(/\s([\w:.-]+)\s*=\s*(["'])(.*?)\2/gs)) {
      if (key !== 'id') continue;
      assert(!svgIds.has(value), `Duplicate SVG id: ${value}`);
      svgIds.add(value);
    }
  }
  for (const id of ids) assert(svgIds.has(id), `Missing SVG id: ${id}`);
  console.log(JSON.stringify({ ...counts, svg_ids: svgIds.size }));
}

try {
  check(process.argv[2]);
} catch (error) {
  console.error('Scene check failed:', error.message);
  process.exitCode = 1;
}
