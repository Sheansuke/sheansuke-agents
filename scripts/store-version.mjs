import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

// Preserve the existing 1.2.6.0 beta.6 package while ordering later releases.
export function storeVersion(version) {
  const match = /^(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?$/.exec(version);
  if (!match) throw new Error('Expected x.y.z or x.y.z-beta.n');
  const [, major, minor, patch, beta] = match;
  const parts = [Number(major) + 1, Number(minor), Number(patch) * 1000 + (beta === undefined ? 999 : Number(beta))];
  if ((beta !== undefined && (Number(beta) < 1 || Number(beta) > 998)) ||
      parts.some(part => !Number.isSafeInteger(part) || part > 65535)) {
    throw new Error('Version exceeds the supported MSIX mapping');
  }
  return `${parts.join('.')}.0`;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const config = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8'));
  const tag = process.env.RELEASE_TAG;
  if (tag && tag !== `v${config.version}`) throw new Error('Release tag does not match the Tauri version');
  console.log(storeVersion(config.version));
}
