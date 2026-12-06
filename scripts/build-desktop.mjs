import { spawnSync } from 'node:child_process';

const targets = { mac: ['darwin', 'dmg'], linux: ['linux', 'deb'], windows: ['win32', 'nsis'] };
const target = process.argv[2];
if (!targets[target]) throw new Error('Plataforma desconocida. Usa mac, linux o windows.');
const [platform, bundle] = targets[target];
if (process.platform !== platform) {
  console.error(`build:${target} debe ejecutarse en ${platform}; la compilación cruzada no está configurada.`);
  process.exit(1);
}
const command = process.platform === 'win32' ? 'pnpm.cmd' : 'pnpm';
const result = spawnSync(command, ['exec', 'tauri', 'build', '--bundles', bundle], { stdio: 'inherit', shell: process.platform === 'win32' });
if (result.error) throw result.error;
process.exit(result.status ?? 1);
