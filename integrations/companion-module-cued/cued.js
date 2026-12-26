// Talking to Cued: send commands, ask QLab-style questions, read the replies.
// Cued answers a query sent to `/x` with `/reply/x` carrying a JSON string
// `{ address, status, data }`, to the address and port it came from.

import dgram from 'node:dgram'
import { encode, decode } from './osc.js'

export class CuedConnection {
	/**
	 * @param {{host: string, port: number, passcode?: string, timeoutMs?: number}} opts
	 */
	constructor(opts) {
		this.host = opts.host
		this.port = opts.port
		this.passcode = opts.passcode || ''
		this.timeoutMs = opts.timeoutMs || 1000
		this.pending = new Map() // address → [resolve, reject, timer][]
		this.socket = dgram.createSocket('udp4')
		this.socket.on('message', (msg) => this._onMessage(msg))
		this.socket.on('error', () => {})
		this.ready = new Promise((resolve) => this.socket.bind(0, resolve))
	}

	_onMessage(msg) {
		let m
		try {
			m = decode(msg)
		} catch {
			return
		}
		if (!m.address.startsWith('/reply')) return
		const asked = m.address.slice('/reply'.length)
		const waiting = this.pending.get(asked)
		if (!waiting || waiting.length === 0) return
		const [resolve, , timer] = waiting.shift()
		clearTimeout(timer)
		let body = null
		try {
			body = JSON.parse(m.args[0])
		} catch {
			body = { status: 'error' }
		}
		resolve(body)
	}

	/** Send a command (no reply expected). */
	async send(address, args = []) {
		await this.ready
		const buf = encode(address, args)
		await new Promise((resolve) => this.socket.send(buf, this.port, this.host, () => resolve()))
	}

	/** Ask a question; resolves to the reply's `{status, data}` or rejects on timeout. */
	async query(address, args = []) {
		const p = new Promise((resolve, reject) => {
			const timer = setTimeout(() => {
				const list = this.pending.get(address) || []
				const i = list.findIndex((w) => w[2] === timer)
				if (i >= 0) list.splice(i, 1)
				reject(new Error(`no reply to ${address}`))
			}, this.timeoutMs)
			const list = this.pending.get(address) || []
			list.push([resolve, reject, timer])
			this.pending.set(address, list)
		})
		await this.send(address, args)
		return p
	}

	/** With a passcode set in Cued, every sender must connect first. */
	async connect() {
		if (!this.passcode) return { status: 'ok' }
		return this.query('/connect', [this.passcode])
	}

	/** A snapshot for the buttons: playhead cue, running cues, version. */
	async status() {
		const [version, number, name, running] = await Promise.all([
			this.query('/version'),
			this.query('/cue/playhead/number'),
			this.query('/cue/playhead/displayName'),
			this.query('/runningCues'),
		])
		const ok = (r) => (r && r.status === 'ok' ? r.data : null)
		const list = ok(running) || []
		return {
			version: ok(version) || '',
			playheadNumber: ok(number) || '',
			playheadName: ok(name) || '',
			running: list.map((c) => ({ number: c.number || '', name: c.listName || c.name || '' })),
		}
	}

	close() {
		for (const list of this.pending.values()) for (const [, reject, timer] of list) {
			clearTimeout(timer)
			reject(new Error('closed'))
		}
		this.pending.clear()
		try {
			this.socket.close()
		} catch {
			/* already closed */
		}
	}
}

