// Run the module against a real Cued, without Companion: a stand-in host
// records what the module tells Companion. Not part of `npm test` (it needs
// Cued running with OSC input on). Usage:
//   node test/smoke-live.mjs [port]
import CuedInstance from '../main.js'

const port = Number(process.argv[2] || 53001)
const calls = {}
const host = new Proxy(
	{ _isInstanceContext: true, id: 'smoke', label: 'cued', upgradeScripts: [] },
	{
		get(target, key) {
			if (key in target) return target[key]
			return (...args) => {
				;(calls[key] ||= []).push(args)
			}
		},
	},
)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const inst = new CuedInstance(host)
await inst.init({ host: '127.0.0.1', port, passcode: '', poll: 150 })
await sleep(600)

const last = (k) => (calls[k] || []).at(-1)
const vars = () => Object.assign({}, ...(calls.setVariableValues || []).map((a) => a[0]))
const actions = last('setActionDefinitions')[0]
const feedbacks = last('setFeedbackDefinitions')[0]
const [structure, presets] = last('setPresetDefinitions')
console.log('status:', last('updateStatus'))
console.log('actions:', Object.keys(actions).length, '· feedbacks:', Object.keys(feedbacks).length,
	'· presets:', Object.keys(presets).length, 'in', structure.map((s) => s.name).join('/'))
for (const s of structure) for (const id of s.definitions) if (!presets[id]) throw new Error(`section lists missing preset ${id}`)
console.log('before:', vars().playhead_number, vars().playhead_name, '| running', vars().running_count)

await actions.playhead_set.callback({ options: { cue: '5' } })
await sleep(300)
await actions.go.callback({ options: {} })
await sleep(500)
console.log('after GO:', vars().playhead_number, vars().playhead_name, '| running', vars().running_count, vars().running_first)
console.log('feedback "running":', feedbacks.running.callback({ options: {} }),
	'· cue 5 running:', feedbacks.cue_running.callback({ options: { cue: '5' } }),
	'· standby is 6:', feedbacks.playhead_is.callback({ options: { cue: '6' } }))
await actions.stop_all.callback({ options: {} })
await sleep(500)
console.log('after Stop all: running', vars().running_count)
await inst.destroy()
