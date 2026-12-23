import test from 'node:test';
import assert from 'node:assert/strict';
import {
  PREFLIGHT_BUFFER_BYTES,
  checkPreflightSpace,
  evaluateThreeWaySaveSync,
  classifyDuplicatePair,
  resolveCanonicalPath,
  isAllowedFreeLicense,
  formatBytes,
} from './vaultEngine';

test('checkPreflightSpace enforces required + 512 MiB buffer guard', () => {
  const isoSize = 1_459_978_240; // GameCube ISO
  const exactPass = checkPreflightSpace(isoSize, isoSize + PREFLIGHT_BUFFER_BYTES);
  assert.equal(exactPass.ok, true);
  assert.equal(exactPass.shortfallBytes, 0);

  const fail = checkPreflightSpace(isoSize, isoSize + PREFLIGHT_BUFFER_BYTES - 1);
  assert.equal(fail.ok, false);
  assert.equal(fail.shortfallBytes, 1);
});

test('evaluateThreeWaySaveSync never relies on mtime and halts on divergence', () => {
  assert.equal(evaluateThreeWaySaveSync('h1', 'h1', 'h0'), 'UpToDate');
  assert.equal(evaluateThreeWaySaveSync('h0', 'h2', 'h0'), 'PullRemote');
  assert.equal(evaluateThreeWaySaveSync('h2', 'h0', 'h0'), 'PushLocal');
  assert.equal(evaluateThreeWaySaveSync('h_local', 'h_remote', 'h_base'), 'SaveConflict');
});

test('classifyDuplicatePair separates Exact Duplicates from Format Variants and ignores ports/ and <1 MiB', () => {
  const rvz = {
    relPath: 'games/GMSE01/SuperMarioSunshine.rvz',
    gameId: 'GMSE01',
    sizeBytes: 1_120_000_000,
    partialHash: 'p_rvz',
    blake3Hash: 'b_rvz',
    format: 'rvz',
  };
  const iso = {
    relPath: 'games/GMSE01/SuperMarioSunshine.iso',
    gameId: 'GMSE01',
    sizeBytes: 1_459_978_240,
    partialHash: 'p_iso',
    blake3Hash: 'b_iso',
    format: 'iso',
  };
  const exactCopy = {
    ...rvz,
    relPath: 'inbox/SuperMarioSunshine_backup.rvz',
  };
  const portDll = {
    relPath: 'ports/windows/GMSE01/SDL2.dll',
    gameId: 'GMSE01',
    sizeBytes: 2_500_000,
    partialHash: 'p_dll',
    blake3Hash: 'b_dll',
    format: 'dll',
  };

  assert.equal(classifyDuplicatePair(rvz, iso), 'FormatVariant');
  assert.equal(classifyDuplicatePair(rvz, exactCopy), 'ExactDuplicate');
  assert.equal(classifyDuplicatePair(portDll, { ...portDll, relPath: 'ports/windows/GZLE01/SDL2.dll' }), 'Ignore');
});

test('resolveCanonicalPath enforces strict relative paths and tiered encryption policy', () => {
  const game = resolveCanonicalPath('game', 'WindWaker.rvz', 'GZLE01');
  assert.equal(game.relPath, 'games/GZLE01/WindWaker.rvz');
  assert.equal(game.encrypted, true);
  assert.equal(game.hiddenFromGamesList, false);

  const sys = resolveCanonicalPath('system', 'prod.keys');
  assert.equal(sys.relPath, 'system/prod.keys');
  assert.equal(sys.encrypted, true);
  assert.equal(sys.hiddenFromGamesList, true);

  const port = resolveCanonicalPath('port', 'soh.apk', 'CZLE01', 'quest');
  assert.equal(port.relPath, 'ports/quest/CZLE01/soh.apk');
  assert.equal(port.encrypted, false);

  const mod = resolveCanonicalPath('mod', 'hd_textures.o2r', 'CZLE01');
  assert.equal(mod.relPath, 'mods/CZLE01/hd_textures.o2r');
  assert.equal(mod.encrypted, false);

  const save = resolveCanonicalPath('save', 'slot01.sav', 'GZLE01');
  assert.equal(save.relPath, 'saves/GZLE01/slot01.sav');
  assert.equal(save.encrypted, false);
});

test('isAllowedFreeLicense accepts PD, CC0, CC-BY, CC-BY-SA and rejects non-free', () => {
  assert.equal(isAllowedFreeLicense('CC BY-SA 4.0'), true);
  assert.equal(isAllowedFreeLicense('Public domain'), true);
  assert.equal(isAllowedFreeLicense('CC0'), true);
  assert.equal(isAllowedFreeLicense('Copyrighted'), false);
  assert.equal(formatBytes(1_459_978_240), '1.36 GB');
});
