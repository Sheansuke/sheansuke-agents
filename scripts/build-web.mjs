import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

function run(command, args) {
  const result = spawnSync(command, args, { stdio: 'inherit', shell: process.platform === 'win32' });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
run('pnpm', ['run', 'build']);
run('cargo', ['build', '--release', '--locked']);
const out = join('dist-web', `${process.platform}-${process.arch}`);
mkdirSync(out, { recursive: true });
const binary = `sheansuke-agents${process.platform === 'win32' ? '.exe' : ''}`;
cpSync(join('target', 'release', binary), join(out, binary));
rmSync(join(out, 'dist'), { recursive: true, force: true });
cpSync('dist', join(out, 'dist'), { recursive: true });
if (!existsSync(join(out, 'demo'))) cpSync('demo', join(out, 'demo'), { recursive: true });
cpSync('Cargo.toml', join(out, 'Cargo.toml'));
if (process.platform === 'win32') {
  writeFileSync(join(out, 'iniciar.bat'), '@echo off\r\ncd /d "%~dp0"\r\necho Se abre en el navegador. Si no, usa el enlace con codigo que aparece abajo.\r\nsheansuke-agents.exe\r\npause\r\n');
} else {
  writeFileSync(join(out, 'iniciar.sh'), '#!/bin/sh\ncd "$(dirname "$0")" || exit 1\necho "Se abre en el navegador. Si no, usa el enlace con codigo que aparece abajo."\nexec ./sheansuke-agents\n', { mode: 0o755 });
}
console.log(`Distribución web creada en ${out}`);
