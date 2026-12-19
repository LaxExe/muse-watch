// The watch's recording: blocks of 30 ms, 8 kHz mono IMA ADPCM, each with its own start state (3 bytes + 120).

export const BLOCK = 123;
const STEPS = [
  7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118,
  130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060,
  1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484,
  7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const MOVES = [-1, -1, -1, -1, 2, 4, 6, 8];

/** @param {Uint8Array} blocks */
export function decode(blocks) {
  const out = new Int16Array((blocks.length / BLOCK) * 240);
  let o = 0;
  for (let b = 0; b < blocks.length; b += BLOCK) {
    let value = ((blocks[b] | (blocks[b + 1] << 8)) << 16) >> 16;
    let index = Math.min(blocks[b + 2], 88);
    for (let i = b + 3; i < b + BLOCK; i++) {
      for (const code of [blocks[i] & 15, blocks[i] >> 4]) {
        const step = STEPS[index];
        let diff = step >> 3;
        if (code & 4) diff += step;
        if (code & 2) diff += step >> 1;
        if (code & 1) diff += step >> 2;
        value = Math.max(-32768, Math.min(32767, code & 8 ? value - diff : value + diff));
        index = Math.max(0, Math.min(88, index + MOVES[code & 7]));
        out[o++] = value;
      }
    }
  }
  return out;
}

/** 16 kHz, the rate Whisper works at, as WAV bytes. @param {Int16Array} pcm 8 kHz */
export function double(pcm) {
  const bytes = new Uint8Array(pcm.length * 4), v = new DataView(bytes.buffer);
  for (let i = 0; i < pcm.length; i++) {
    const next = i + 1 < pcm.length ? pcm[i + 1] : pcm[i];
    v.setInt16(i * 4, pcm[i], true);
    v.setInt16(i * 4 + 2, (pcm[i] + next) >> 1, true);
  }
  return bytes;
}

/** The start of a WAV file with `size` bytes of sound. */
export function wavHead(size) {
  const bytes = new Uint8Array(44), v = new DataView(bytes.buffer);
  const tag = (at, s) => [...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
  tag(0, "RIFF"); v.setUint32(4, size + 36, true); tag(8, "WAVEfmt ");
  v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
  v.setUint32(24, 16000, true); v.setUint32(28, 32000, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true);
  tag(36, "data"); v.setUint32(40, size, true);
  return bytes;
}
