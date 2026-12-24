// node web/try.mjs FILE.wasm LIST.json : the whole way that the page goes.
import { readFile } from 'node:fs/promises';

const [program, list] = await Promise.all(process.argv.slice(2, 4).map((f) => readFile(f)));
const { instance } = await WebAssembly.instantiate(program, {});
const { memory, room, check, about } = instance.exports;
const answer = (place) => {
  const length = new DataView(memory.buffer).getUint32(place, true);
  return JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, place + 4, length)));
};
const made = answer(about());
if (made.systems.length !== 4) throw new Error('the tables are not there');
const place = room(list.length);
new Uint8Array(memory.buffer, place, list.length).set(list);
const { html, error } = answer(check(place, list.length));
if (error) throw new Error(error);
if (!html.includes('lf-answer') || !html.includes('lf-parts')) throw new Error('the answer is not whole');
console.log(`${made.made}: ${/lf-answer">([^<]+)/.exec(html)[1]}`);
