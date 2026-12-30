// Prints the pictures and films of the website in its one ink. Needs ffmpeg, and only has to run after one of them has
// changed: node ink.mjs
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync } from 'node:fs';

process.chdir(import.meta.dirname);
const OUT = '../website/';
const pages = readdirSync('pages').map((f) => readFileSync(`pages/${f}`, 'utf8')).join('');
// From #2b6777, where the picture is black, to white.
const INK = 'format=gray,format=rgb24,lutrgb=r=43+val*212/255:g=103+val*152/255:b=119+val*136/255';
const print = (from, to, ...how) => execFileSync('ffmpeg', ['-v', 'error', '-y', '-i', OUT + from, '-vf', INK, ...how, OUT + to]);
mkdirSync(`${OUT}images/ink`, { recursive: true });
for (const name of new Set([...pages.matchAll(/images\/ink\/([\w-]+\.(?:webp|jpg))/g)].map((m) => m[1]))) {
  print(`${name.endsWith('.jpg') ? 'loops' : 'images'}/${name}`, `images/ink/${name}`, '-q:v', name.endsWith('.jpg') ? '3' : '88');
}
for (const name of ['main', 'agents']) {
  print(`films/${name}.jpg`, `films/${name}-ink.jpg`, '-q:v', '3');
  print(`films/${name}.mp4`, `films/${name}-ink.mp4`, '-c:v', 'libx264', '-crf', '24', '-preset', 'slow', '-pix_fmt', 'yuv420p', '-an', '-movflags', '+faststart');
}
