// Bitfocus Companion module for Cued (show control): Stream Deck and other
// surfaces get GO, Stop, Pause, Playhead moves and per-cue control, with the
// standby cue and what's running shown on the buttons.
//
// It speaks Cued's QLab-compatible OSC (Preferences → Network → OSC input):
// commands are fire-and-forget; status is polled with QLab-style queries.

import { InstanceBase, InstanceStatus, combineRgb, Regex } from '@companion-module/base'
import { CuedConnection } from './cued.js'

const GREEN = combineRgb(34, 197, 94)
const RED = combineRgb(220, 38, 38)
const AMBER = combineRgb(245, 158, 11)
const BLACK = combineRgb(0, 0, 0)
const WHITE = combineRgb(255, 255, 255)
const GREY = combineRgb(40, 42, 48)

const cueOption = {
	type: 'textinput',
	id: 'cue',
	label: 'Cue number',
	default: '1',
	useVariables: true,
}

export default class CuedInstance extends InstanceBase {
	async init(config) {
		this.config = config
		this.state = { connected: false, playheadNumber: '', playheadName: '', running: [], version: '' }
		this.setActionDefinitions(this.actions())
		this.setFeedbackDefinitions(this.feedbacks())
		this.setVariableDefinitions(this.variables())
		const { structure, presets } = this.presets()
		this.setPresetDefinitions(structure, presets)
		this.start()
	}

	async destroy() {
		this.stop()
	}

	async configUpdated(config) {
		this.config = config
		this.stop()
		this.start()
	}

	getConfigFields() {
		return [
			{
				type: 'static-text',
				id: 'info',
				width: 12,
				label: 'Setup',
				value: 'In Cued: Preferences → Network → OSC input, turn it on and note the port.',
			},
			{ type: 'textinput', id: 'host', label: 'Cued computer (IP or name)', width: 8, default: '127.0.0.1', regex: Regex.HOSTNAME },
			{ type: 'number', id: 'port', label: 'OSC port', width: 4, default: 53001, min: 1, max: 65535 },
			{ type: 'textinput', id: 'passcode', label: 'OSC passcode (if set in Cued)', width: 8, default: '' },
			{ type: 'number', id: 'poll', label: 'Status refresh (ms)', width: 4, default: 250, min: 100, max: 5000 },
		]
	}

	start() {
		const { host = '127.0.0.1', port = 53001, passcode = '', poll = 250 } = this.config || {}
		this.conn = new CuedConnection({ host, port: Number(port), passcode, timeoutMs: 1000 })
		this.updateStatus(InstanceStatus.Connecting)
		let busy = false
		const tick = async () => {
			if (busy) return
			busy = true
			try {
				if (!this.state.connected && passcode) {
					const r = await this.conn.connect()
					if (r.status !== 'ok') throw new Error('Cued refused the passcode')
				}
				const s = await this.conn.status()
				this.state = { ...s, connected: true }
				this.updateStatus(InstanceStatus.Ok)
			} catch (e) {
				if (this.state.connected) this.log('warn', `Lost Cued: ${e.message}`)
				this.state = { ...this.state, connected: false, running: [] }
				this.updateStatus(InstanceStatus.ConnectionFailure, e.message)
			} finally {
				busy = false
				this.publish()
			}
		}
		void tick()
		this.timer = setInterval(tick, Math.max(100, Number(poll) || 250))
	}

	stop() {
		if (this.timer) clearInterval(this.timer)
		this.timer = null
		if (this.conn) this.conn.close()
		this.conn = null
	}

	publish() {
		const s = this.state
		this.setVariableValues({
			connected: s.connected ? 'yes' : 'no',
			version: s.version,
			playhead_number: s.playheadNumber,
			playhead_name: s.playheadName,
			running_count: String(s.running.length),
			running_names: s.running.map((c) => c.name).join(', '),
			running_first: s.running[0] ? s.running[0].name : '',
		})
		this.checkFeedbacks('running', 'cue_running', 'playhead_is', 'connected')
	}

	async send(address, args = []) {
		if (!this.conn) return
		try {
			await this.conn.send(address, args)
		} catch (e) {
			this.log('error', `Couldn't send ${address}: ${e.message}`)
		}
	}

	/** Option values arrive with variables already filled in (API 2). */
	cueNumber(action) {
		return String(action.options.cue ?? '').trim()
	}

	actions() {
		const simple = (name, address, description) => ({
			name,
			description,
			options: [],
			callback: () => this.send(address),
		})
		const perCue = (name, verb) => ({
			name,
			options: [cueOption],
			callback: async (action) => {
				const n = this.cueNumber(action)
				if (n) await this.send(`/cue/${n}/${verb}`)
			},
		})
		return {
			go: simple('GO', '/go', 'Fire the cue on the Playhead'),
			stop_all: simple('Stop all', '/stop', 'Stop everything (audio fades out briefly)'),
			hard_stop_all: simple('Hard stop all', '/hardStop', 'Cut everything at once'),
			pause_all: simple('Pause all', '/pause'),
			resume_all: simple('Resume all', '/resume'),
			playhead_next: simple('Playhead: next cue', '/playhead/next'),
			playhead_previous: simple('Playhead: previous cue', '/playhead/previous'),
			playhead_set: {
				name: 'Playhead: go to cue',
				options: [cueOption],
				callback: async (action) => {
					const n = this.cueNumber(action)
					if (n) await this.send(`/playhead/${n}`)
				},
			},
			go_cue: {
				name: 'GO from cue',
				description: 'Put the Playhead on a cue and GO',
				options: [cueOption],
				callback: async (action) => {
					const n = this.cueNumber(action)
					if (n) await this.send(`/go/${n}`)
				},
			},
			cue_start: perCue('Cue: start', 'start'),
			cue_stop: perCue('Cue: stop', 'stop'),
			cue_hard_stop: perCue('Cue: hard stop', 'hardStop'),
			cue_pause: perCue('Cue: pause', 'pause'),
			cue_resume: perCue('Cue: resume', 'resume'),
			cue_toggle_pause: perCue('Cue: pause / resume', 'togglePause'),
			custom: {
				name: 'Send any OSC command',
				description: 'Any address from Cued\'s OSC dictionary, e.g. /cue/3/level/0/0 -6',
				options: [
					{ type: 'textinput', id: 'address', label: 'Address', default: '/go', useVariables: true },
					{ type: 'textinput', id: 'args', label: 'Arguments (space-separated, optional)', default: '', useVariables: true },
				],
				callback: async (action) => {
					const address = String(action.options.address ?? '').trim()
					const raw = String(action.options.args ?? '').trim()
					const args = raw ? raw.split(/\s+/).map((a) => (/^-?\d+(\.\d+)?$/.test(a) ? Number(a) : a)) : []
					if (address.startsWith('/')) await this.send(address, args)
				},
			},
		}
	}

	feedbacks() {
		return {
			connected: {
				type: 'boolean',
				name: 'Connected to Cued',
				defaultStyle: { bgcolor: GREEN, color: BLACK },
				options: [],
				callback: () => this.state.connected,
			},
			running: {
				type: 'boolean',
				name: 'Something is running',
				defaultStyle: { bgcolor: GREEN, color: BLACK },
				options: [],
				callback: () => this.state.running.length > 0,
			},
			cue_running: {
				type: 'boolean',
				name: 'A cue is running',
				defaultStyle: { bgcolor: GREEN, color: BLACK },
				options: [{ ...cueOption, useVariables: false }],
				callback: (fb) => this.state.running.some((c) => c.number === String(fb.options.cue)),
			},
			playhead_is: {
				type: 'boolean',
				name: 'A cue is standing by (on the Playhead)',
				defaultStyle: { bgcolor: AMBER, color: BLACK },
				options: [{ ...cueOption, useVariables: false }],
				callback: (fb) => this.state.playheadNumber === String(fb.options.cue),
			},
		}
	}

	variables() {
		return {
			connected: { name: 'Connected (yes / no)' },
			version: { name: 'Cued version' },
			playhead_number: { name: 'Standby cue: number' },
			playhead_name: { name: 'Standby cue: name' },
			running_count: { name: 'Cues running' },
			running_names: { name: 'Running cues (names)' },
			running_first: { name: 'First running cue (name)' },
		}
	}

	presets() {
		const button = (name, text, bgcolor, color, actionId, feedbacks = []) => ({
			type: 'simple',
			name,
			style: { text, size: 'auto', color, bgcolor },
			steps: [{ down: [{ actionId, options: {} }], up: [] }],
			feedbacks,
		})
		const status = (name, text, feedbacks = []) => ({
			type: 'simple',
			name,
			style: { text, size: '14', color: WHITE, bgcolor: GREY },
			steps: [{ down: [], up: [] }],
			feedbacks,
		})
		const presets = {
			go: button('GO (shows the standby cue)', 'GO\n$(cued:playhead_number) $(cued:playhead_name)', GREEN, BLACK, 'go'),
			stop: button('Stop all', 'STOP\nALL', RED, WHITE, 'stop_all'),
			hard_stop: button('Hard stop all', 'HARD\nSTOP', combineRgb(127, 29, 29), WHITE, 'hard_stop_all'),
			pause: button('Pause all', 'PAUSE', GREY, WHITE, 'pause_all', [
				{ feedbackId: 'running', options: {}, style: { bgcolor: AMBER, color: BLACK } },
			]),
			resume: button('Resume all', 'RESUME', GREY, WHITE, 'resume_all'),
			next: button('Playhead: next', 'NEXT ▼', GREY, WHITE, 'playhead_next'),
			previous: button('Playhead: previous', 'PREV ▲', GREY, WHITE, 'playhead_previous'),
			standby: status('Standby cue', 'NEXT\n$(cued:playhead_number)\n$(cued:playhead_name)'),
			running_status: status('What is running', '$(cued:running_count) running\n$(cued:running_first)', [
				{ feedbackId: 'running', options: {}, style: { bgcolor: GREEN, color: BLACK } },
			]),
		}
		const structure = [
			{ id: 'transport', name: 'Transport', definitions: ['go', 'stop', 'hard_stop', 'pause', 'resume'] },
			{ id: 'playhead', name: 'Playhead', definitions: ['next', 'previous'] },
			{ id: 'status', name: 'Status', definitions: ['standby', 'running_status'] },
		]
		return { structure, presets }
	}
}

/** No upgrades yet: this is the first version. */
export const UpgradeScripts = []
