import { createRoot } from 'react-dom/client'
import { useState, useEffect, type FormEvent } from 'react'
import { GlassInput } from './.sources/glass-input'
import { GlassButton } from './.sources/glass-button'

// This script only runs in the isolated local view, never on a website.
declare const webkit: { messageHandlers: { start: { postMessage: (s: string) => void } } }
const send = (s: string) => webkit.messageHandlers.start.postMessage(s)
const icon = (path: string) => (
  <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor"
       strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d={path} /></svg>
)
const tools = [
  ['Bookmarks', 'bookmarks', 'M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4-6 4Z'],
  ['History', 'history', 'M3 5v5h5M3.3 10A9 9 0 1 1 4 16M12 7v5l3 2'],
  ['Extensions', 'extensions', 'M4 4h5a2.6 2.6 0 1 1 5.2 0H19v5a2.6 2.6 0 1 1 0 5.2V20h-5a2.6 2.6 0 1 0-5.2 0H4v-5a2.6 2.6 0 1 0 0-5.2Z'],
  ['Import Chrome', 'import', 'M12 3v12M6.5 10 12 15.5 17.5 10M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4'],
  ['Settings', 'settings', 'M4 7h3M12 7h8M4 17h8M17 17h3M12 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M17 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0'],
]
interface Site { name: string; host: string; letter: string }
const encoded = document.body.dataset.sites
const sites: Site[] | null = encoded
  ? JSON.parse(new TextDecoder().decode(Uint8Array.from(atob(encoded), c => c.charCodeAt(0))))
  : null
const shortcuts = sites ? sites.map((site, index) => ({
  ...site, action: 'shortcut ' + index, path: '',
})) : tools.map(([name, action, path]) => ({ name, action, path, host: '', letter: '' }))
if (sites && sites.length < 10) {
  shortcuts.push({name: 'Add shortcut', action: 'add-shortcut', path: 'M12 4v16M4 12h16', host: '', letter: ''})
}
const clock = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', hour12: document.body.dataset.twelve === 'true' })
const date = new Intl.DateTimeFormat(undefined, { weekday: 'long', month: 'long', day: 'numeric' })

function NewTab() {
  const [now, setNow] = useState(new Date())
  useEffect(() => {
    send('ready')
    const observer = new MutationObserver(reportRenderer)
    const report = setTimeout(() => send('css'), 2400)
    function reportRenderer() {
      if (document.querySelector('[data-glass-ready]')) {
        clearTimeout(report)
        observer.disconnect()
        send('webgl')
      }
    }
    observer.observe(document.body, {subtree: true, attributeFilter: ['data-glass-ready']})
    reportRenderer()
    const id = setInterval(() => {
      if (!document.hidden) setNow(new Date())
    }, 10000)
    const update = () => setNow(new Date())
    document.addEventListener('visibilitychange', update)
    return () => { observer.disconnect(); clearInterval(id); clearTimeout(report); document.removeEventListener('visibilitychange', update) }
  }, [])
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const value = new FormData(e.currentTarget).get('address')
    if (typeof value === 'string' && value.trim()) send('visit ' + value)
  }
  return <>
    <main>
      {document.body.dataset.clock === 'true' && <>
        <time dateTime={now.toISOString()}>{clock.format(now)}</time>
        <p className="calendar">{date.format(now)}</p>
      </>}
      <form onSubmit={submit} autoComplete="off">
        <GlassInput tint={0.48} name="address" placeholder="Search the web or enter an address"
          aria-label="Search or enter an address" size="lg" className="w-full" autoCapitalize="off"
          start={icon('M20.5 20.5 16 16M18 10.8a7.2 7.2 0 1 1-14.4 0 7.2 7.2 0 1 1 14.4 0')} />
        <GlassButton tint={0.35} type="submit" className="round" size="lg" aria-label="Go">
          {icon('M4 12h16M13 5l7 7-7 7')}
        </GlassButton>
      </form>
      {document.body.dataset.tools === 'yes' && <nav aria-label="Shortcuts"
        className={shortcuts.length > 5 ? 'two-rows' : ''}
        style={{gridTemplateColumns: `repeat(${Math.min(5, shortcuts.length)}, minmax(0, 1fr))`,
                maxWidth: `${shortcuts.length * 20}%`}}>
        {shortcuts.map(({name, action, path, host, letter}) =>
          <div className="tool" key={action} title={host || undefined}>
            <GlassButton tint={0.35} className="round" size="lg" aria-label={name} onClick={() => send(action)}>
              {letter ? <b className="initial">{letter}</b> : icon(path)}
            </GlassButton>
            <span>{name}</span>
          </div>
        )}
      </nav>}
    </main>
    <footer>
      <GlassButton tint={0.35} className="customize" size="md" onClick={() => send('appearance')}
        iconPosition="start" icon={icon('m4 16-1 5 5-1L21 7 17 3ZM14 6l4 4')}>Customize</GlassButton>
    </footer>
  </>
}

createRoot(document.getElementById('root')!).render(<NewTab />)
