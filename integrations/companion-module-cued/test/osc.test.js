import test from 'node:test'
import assert from 'node:assert'
import { encode, decode } from '../osc.js'

test('round-trips ints, floats and strings', () => {
	const m = decode(encode('/cue/1/level/0/0', [3, -6.5, 'hello']))
	assert.strictEqual(m.address, '/cue/1/level/0/0')
	assert.deepStrictEqual(m.args, [3, -6.5, 'hello'])
})

test('pads strings to four bytes', () => {
	assert.strictEqual(encode('/go').length % 4, 0)
	assert.strictEqual(encode('/abc').length % 4, 0) // "/abc" + NUL needs a whole extra word
	assert.strictEqual(decode(encode('/abc')).address, '/abc')
})

test('rejects junk', () => {
	assert.throws(() => decode(Buffer.from('hello')))
})
