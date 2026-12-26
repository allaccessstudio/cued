// Minimal OSC 1.0 encoding/decoding: what Cued's OSC needs (int, float,
// string arguments; single messages). No dependencies.

function pad4(n) {
	return (4 - (n % 4)) % 4
}

function encodeString(s) {
	const raw = Buffer.from(String(s), 'utf8')
	return Buffer.concat([raw, Buffer.alloc(1 + pad4(raw.length + 1))])
}

/** Encode `address` with `args` (numbers → int if integral else float, strings). */
export function encode(address, args = []) {
	let tags = ','
	const parts = []
	for (const a of args) {
		if (typeof a === 'number' && Number.isInteger(a)) {
			tags += 'i'
			const b = Buffer.alloc(4)
			b.writeInt32BE(a)
			parts.push(b)
		} else if (typeof a === 'number') {
			tags += 'f'
			const b = Buffer.alloc(4)
			b.writeFloatBE(a)
			parts.push(b)
		} else {
			tags += 's'
			parts.push(encodeString(a))
		}
	}
	return Buffer.concat([encodeString(address), encodeString(tags), ...parts])
}

function readString(buf, off) {
	let end = off
	while (end < buf.length && buf[end] !== 0) end++
	const s = buf.toString('utf8', off, end)
	const next = end + 1 + pad4(end + 1 - off)
	return [s, next]
}

/** Decode one OSC message: { address, args }. Throws on malformed input. */
export function decode(buf) {
	let [address, off] = readString(buf, 0)
	if (!address.startsWith('/')) throw new Error('not an OSC message')
	let tags = ','
	if (off < buf.length) [tags, off] = readString(buf, off)
	const args = []
	for (const t of tags.slice(1)) {
		if (t === 'i') {
			args.push(buf.readInt32BE(off))
			off += 4
		} else if (t === 'f') {
			args.push(buf.readFloatBE(off))
			off += 4
		} else if (t === 's') {
			let s
			;[s, off] = readString(buf, off)
			args.push(s)
		} else if (t === 'T') args.push(true)
		else if (t === 'F') args.push(false)
		else throw new Error(`unsupported OSC type ${t}`)
	}
	return { address, args }
}

