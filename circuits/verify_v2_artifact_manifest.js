'use strict';

const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const REQUIRED_ARTIFACTS = ['circuit_source', 'r1cs', 'wasm', 'ptau', 'zkey', 'verification_key'];
const HEX_256 = /^[a-f0-9]{64}$/;
const GIT_SHA = /^[a-f0-9]{40}$/;

function fail(message) {
  throw new Error('Invalid v2 artifact manifest: ' + message);
}

function validateManifest(manifest) {
  if (!manifest || typeof manifest !== 'object' || Array.isArray(manifest)) fail('root must be an object');
  if (manifest.schema_version !== 1) fail('schema_version must be 1');
  if (manifest.protocol !== 'zerowage-payroll-v2') fail('protocol must be zerowage-payroll-v2');
  if (!GIT_SHA.test(manifest.source_revision || '')) fail('source_revision must be a full 40-character commit SHA');
  if (!manifest.generated_at || Number.isNaN(Date.parse(manifest.generated_at))) fail('generated_at must be an ISO-8601 timestamp');

  for (const tool of ['circom', 'circomlib', 'snarkjs']) {
    if (typeof manifest.toolchain?.[tool] !== 'string' || !manifest.toolchain[tool].trim()) {
      fail('toolchain.' + tool + ' must be a pinned, non-empty version');
    }
  }

  for (const name of REQUIRED_ARTIFACTS) {
    const artifact = manifest.artifacts?.[name];
    if (!artifact || typeof artifact !== 'object') fail('artifacts.' + name + ' is required');
    if (typeof artifact.path !== 'string' || !artifact.path.trim()) fail('artifacts.' + name + '.path is required');
    if (path.isAbsolute(artifact.path)) fail('artifact paths must be relative to the manifest directory: ' + name);
    if (!HEX_256.test(artifact.sha256 || '')) fail('artifacts.' + name + '.sha256 must be lowercase SHA-256 hex');
  }

  const ceremony = manifest.ceremony;
  if (!ceremony || !HEX_256.test(ceremony.transcript_sha256 || '')) {
    fail('ceremony.transcript_sha256 must be a SHA-256 digest of the retained ceremony transcript');
  }
  if (!Array.isArray(ceremony.participants) || ceremony.participants.length < 1) {
    fail('ceremony.participants must list at least one independently identified contribution');
  }
  if (ceremony.contribution_count !== ceremony.participants.length) {
    fail('ceremony.contribution_count must equal the participants array length');
  }
  ceremony.participants.forEach((participant, index) => {
    if (!participant || typeof participant.id !== 'string' || !participant.id.trim()) {
      fail('ceremony.participants[' + index + '].id is required');
    }
    if (!HEX_256.test(participant.contribution_sha256 || '')) {
      fail('ceremony.participants[' + index + '].contribution_sha256 must be SHA-256 hex');
    }
  });
}

function resolveArtifact(root, relativePath) {
  const target = path.resolve(root, relativePath);
  const relative = path.relative(root, target);
  if (relative === '..' || relative.startsWith('..' + path.sep) || path.isAbsolute(relative)) {
    fail('artifact path escapes the manifest directory: ' + relativePath);
  }
  let realRoot;
  let realTarget;
  try {
    realRoot = fs.realpathSync(root);
    realTarget = fs.realpathSync(target);
  } catch {
    fail('artifact file does not exist: ' + relativePath);
  }
  const realRelative = path.relative(realRoot, realTarget);
  if (realRelative === '..' || realRelative.startsWith('..' + path.sep) || path.isAbsolute(realRelative)) {
    fail('artifact symlink escapes the manifest directory: ' + relativePath);
  }
  if (!fs.statSync(realTarget).isFile()) fail('artifact is not a regular file: ' + relativePath);
  return realTarget;
}

function verifyManifest(manifestPath) {
  const absoluteManifest = path.resolve(manifestPath);
  const root = path.dirname(absoluteManifest);
  const manifest = JSON.parse(fs.readFileSync(absoluteManifest, 'utf8'));
  validateManifest(manifest);

  const verified = [];
  for (const name of REQUIRED_ARTIFACTS) {
    const artifact = manifest.artifacts[name];
    const file = resolveArtifact(root, artifact.path);
    const actual = crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
    if (actual !== artifact.sha256) {
      fail(name + ' hash mismatch (expected ' + artifact.sha256 + ', got ' + actual + ')');
    }
    verified.push({ name, path: artifact.path, sha256: actual });
  }
  return { source_revision: manifest.source_revision, verified };
}

if (require.main === module) {
  const manifestPath = process.argv[2];
  if (!manifestPath) {
    process.stderr.write('Usage: node verify_v2_artifact_manifest.js <manifest.json>\n');
    process.exitCode = 2;
  } else {
    try {
      const result = verifyManifest(manifestPath);
      process.stdout.write(
        'Verified ' + result.verified.length + ' v2 artifact hashes for source ' +
        result.source_revision + '. Ceremony metadata is structurally valid; this tool does not assess ceremony security.\n'
      );
    } catch (error) {
      process.stderr.write(String(error.message || error) + '\n');
      process.exitCode = 1;
    }
  }
}

module.exports = { REQUIRED_ARTIFACTS, validateManifest, verifyManifest };
