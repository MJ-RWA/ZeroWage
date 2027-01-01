'use strict';

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const assert = require('node:assert/strict');
const { REQUIRED_ARTIFACTS, verifyManifest } = require('./verify_v2_artifact_manifest');

function fixture() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'zerowage-v2-manifest-'));
  const artifacts = {};
  for (const name of REQUIRED_ARTIFACTS) {
    const filename = name + '.bin';
    const bytes = Buffer.from('fixture:' + name);
    fs.writeFileSync(path.join(root, filename), bytes);
    artifacts[name] = { path: filename, sha256: crypto.createHash('sha256').update(bytes).digest('hex') };
  }
  const manifest = {
    schema_version: 1,
    protocol: 'zerowage-payroll-v2',
    source_revision: 'a'.repeat(40),
    generated_at: '2027-01-01T00:00:00.000Z',
    toolchain: { circom: '2.2.3', circomlib: '2.0.5', snarkjs: '0.7.5' },
    artifacts,
    ceremony: {
      transcript_sha256: 'b'.repeat(64),
      contribution_count: 1,
      participants: [{ id: 'participant-01', contribution_sha256: 'c'.repeat(64) }]
    }
  };
  const manifestPath = path.join(root, 'manifest.json');
  fs.writeFileSync(manifestPath, JSON.stringify(manifest, null, 2));
  return { root, manifest, manifestPath };
}

test('verifies every pinned artifact hash', (t) => {
  const f = fixture();
  t.after(() => fs.rmSync(f.root, { recursive: true, force: true }));
  const result = verifyManifest(f.manifestPath);
  assert.equal(result.verified.length, REQUIRED_ARTIFACTS.length);
  assert.equal(result.source_revision, f.manifest.source_revision);
});

test('rejects an artifact whose bytes changed after manifest creation', (t) => {
  const f = fixture();
  t.after(() => fs.rmSync(f.root, { recursive: true, force: true }));
  fs.appendFileSync(path.join(f.root, 'zkey.bin'), 'tampered');
  assert.throws(() => verifyManifest(f.manifestPath), /zkey hash mismatch/);
});

test('rejects artifact paths that escape the manifest directory', (t) => {
  const f = fixture();
  t.after(() => fs.rmSync(f.root, { recursive: true, force: true }));
  f.manifest.artifacts.r1cs.path = '../outside.r1cs';
  fs.writeFileSync(f.manifestPath, JSON.stringify(f.manifest));
  assert.throws(() => verifyManifest(f.manifestPath), /escapes the manifest directory/);
});

test('requires a pinned source revision and recorded ceremony contributions', (t) => {
  const f = fixture();
  t.after(() => fs.rmSync(f.root, { recursive: true, force: true }));
  f.manifest.source_revision = 'main';
  f.manifest.ceremony.participants = [];
  f.manifest.ceremony.contribution_count = 0;
  fs.writeFileSync(f.manifestPath, JSON.stringify(f.manifest));
  assert.throws(() => verifyManifest(f.manifestPath), /full 40-character commit SHA/);
});
