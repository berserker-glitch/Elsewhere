import { useCallback, useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { listen } from '@tauri-apps/api/event'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { IconContext } from '@phosphor-icons/react'
import {
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronRight,
  CircleAlert,
  FolderClosed,
  Gear,
  Help,
  Keyboard,
  Lock,
  Minus,
  Plus,
  Restore,
  Search,
  Sidebar,
  Square,
  X,
} from './icons'
import { api, platform, type Action, type Snapshot } from './api'
import { Computer, Context, Spinner, statusName, type Page, type Panel, useApp } from './ui'
import { Workspaces } from './Workspaces'
import { ActivityPage, Computers, SettingsPage } from './Pages'
import { CommandMenu, Key, nav, Shortcuts } from './Commands'
import { Panels } from './Panels'
import logo from '../elsewhere-logo.svg'
import '@fontsource-variable/geist'
import '@fontsource-variable/geist-mono'
import './style.css'
import './shell.css'
import './workspace.css'
import './dialogs.css'

type Route = { page: Page; id?: string }

function WindowControls() {
  const [full, maximized] = useState(false)
  useEffect(() => {
    const handle = getCurrentWindow()
    const update = () => void handle.isMaximized().then(maximized)
    update()
    window.addEventListener('resize', update)
    return () => window.removeEventListener('resize', update)
  }, [])
  return (
    <div className="window-controls">
      <button aria-label="Minimize" title="Minimize" onClick={() => getCurrentWindow().minimize()}>
        <Minus />
      </button>
      <button
        aria-label={full ? 'Restore' : 'Maximize'}
        title={full ? 'Restore' : 'Maximize'}
        onClick={() => getCurrentWindow().toggleMaximize()}
      >
        {full ? <Restore /> : <Square />}
      </button>
      <button aria-label="Close window" title="Close window" onClick={() => getCurrentWindow().close()}>
        <X />
      </button>
    </div>
  )
}

function SideNav({ compact }: { compact: boolean }) {
  const { page, go, open, data, selected } = useApp()
  const count = data.invitations.length
  return (
    <aside className={compact ? 'rail' : undefined}>
      <div className="brand" data-tauri-drag-region>
        <img src={logo} alt={compact ? 'Elsewhere' : ''} draggable="false" />
        {!compact && 'Elsewhere'}
      </div>
      <button
        className="search-launch"
        onClick={() => open({ type: 'commands' })}
        aria-label="Command menu"
        title="Search workspaces and actions"
      >
        <Search />
        {!compact && (
          <>
            <span>Search</span>
            <Key>Ctrl K</Key>
          </>
        )}
      </button>
      <nav aria-label="Main">
        {nav.slice(0, 3).map(([id, name, Icon]) => (
          <button
            key={id}
            aria-label={name}
            title={compact ? name : undefined}
            aria-current={id === page && (!selected || compact) ? 'page' : undefined}
            onClick={() => go(id)}
          >
            <Icon weight={id === page && (!selected || compact) ? 'duotone' : 'regular'} />
            {!compact && <span>{name}</span>}
            {id === 'workspaces' && count > 0 && <b className="badge">{count}</b>}
            {id === 'computers' && data.incoming && <b className="badge">1</b>}
          </button>
        ))}
      </nav>
      {!compact && data.workspaces.length > 0 && (
        <>
          <div className="side-heading">
            Your workspaces
            <button
              className="icon"
              aria-label="Create workspace"
              title="New workspace"
              onClick={() => open({ type: 'create' })}
            >
              <Plus />
            </button>
          </div>
          <nav className="side-list" aria-label="Your workspaces">
            {data.workspaces.map((w) => (
              <button
                key={w.id}
                title={w.name + ' · ' + statusName(w.state) + '\n' + w.path}
                onClick={() => go('workspaces', w.id)}
                aria-current={selected === w.id ? 'page' : undefined}
              >
                <FolderClosed weight={selected === w.id ? 'duotone' : 'regular'} />
                <span>{w.name}</span>
                <i aria-hidden className={'mark ' + w.state} />
              </button>
            ))}
          </nav>
        </>
      )}
      <nav className="side-bottom" aria-label="Preferences">
        <button
          onClick={() => go('settings')}
          title={compact ? 'Settings' : undefined}
          aria-label="Settings"
          aria-current={page === 'settings' ? 'page' : undefined}
        >
          <Gear />
          {!compact && (
            <>
              <span>Settings</span>
              <Key>Ctrl ,</Key>
            </>
          )}
        </button>
      </nav>
      <button
        className="this-device"
        onClick={() => go('settings')}
        title={'Edit ' + data.device.name}
        aria-label="Edit this computer"
      >
        <span className="device-icon">
          <Computer os={data.device.os} size={18} />
          <i />
        </span>
        {!compact && (
          <span className="device-meta">
            <strong>{data.device.name}</strong>
            <small>This computer · {platform(data.device.os)}</small>
          </span>
        )}
      </button>
    </aside>
  )
}

function App() {
  const [data, set] = useState<Snapshot | null>(null)
  const [failed, fail] = useState('')
  const [history, navigate] = useState<{ path: Route[]; index: number }>({
    path: [{ page: 'workspaces' }],
    index: 0,
  })
  const { page, id } = history.path[history.index]
  const current = data?.workspaces.find((w) => w.id === id)
  const selected = page === 'workspaces' ? (current?.id ?? null) : null
  const [panel, open] = useState<Panel | null>(null)
  const [editing, setEditing] = useState(false)
  useEffect(() => {
    if (isTauri()) void api.updateGuard(Boolean(panel) || editing)
  }, [panel, editing])
  const [dismissed, setDismissed] = useState('')
  const linkRequest =
    data?.incoming &&
    data.incoming.check !== dismissed &&
    (!panel || panel.type === 'link' || panel.type === 'paste' || panel.type === 'linkServer')
      ? data.incoming
      : null
  const [collapsed, hide] = useState(() => localStorage.getItem('sidebar') === 'hidden')
  const collapse = useCallback(() => hide((v) => !v), [])
  useEffect(() => {
    localStorage.setItem('sidebar', collapsed ? 'hidden' : 'open')
  }, [collapsed])
  const [note, notify] = useState<{ message: string; error: boolean } | null>(null)
  const clock = useRef<number>(0)
  const generation = useRef(0)
  const applied = useRef(0)
  const toast = useCallback((message: string, error = false) => {
    window.clearTimeout(clock.current)
    notify({ message, error })
    clock.current = window.setTimeout(() => notify(null), error ? 8000 : 3400)
  }, [])
  const refresh = useCallback(async () => {
    const id = ++generation.current
    try {
      if (!isTauri()) throw Error('Open Elsewhere in its desktop window to use the local sync engine.')
      const state = await api.snapshot()
      if (id > applied.current) {
        applied.current = id
        set(state)
        fail('')
      }
    } catch (e) {
      if (id === generation.current) fail(String(e))
    }
  }, [])
  useEffect(() => {
    const sub = isTauri() ? listen('updated', refresh) : null
    void refresh()
    window.addEventListener('focus', refresh)
    return () => {
      void sub?.then((unlisten) => unlisten())
      window.removeEventListener('focus', refresh)
    }
  }, [refresh])
  const act = useCallback(
    async (action: Action, message?: string) => {
      try {
        await api.action(action)
        await refresh()
        if (message) toast(message)
        return true
      } catch (e) {
        toast(String(e), true)
        return false
      }
    },
    [refresh, toast],
  )
  const go = useCallback((page: Page, id?: string) => {
    open(null)
    navigate((h) => {
      const last = h.path[h.index]
      if (last.page === page && last.id === id) return h
      const path = [...h.path.slice(0, h.index + 1), { page, id }].slice(-64)
      return { path, index: path.length - 1 }
    })
  }, [])
  const step = useCallback((offset: number) => {
    navigate((h) => ({ ...h, index: Math.min(h.path.length - 1, Math.max(0, h.index + offset)) }))
  }, [])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || linkRequest) return
      const mod = e.ctrlKey || e.metaKey
      const k = e.key.toLowerCase()
      if (panel) {
        if (panel.type === 'commands' && mod && k === 'k') {
          e.preventDefault()
          open(null)
        }
        return
      }
      if (
        (e.target as HTMLElement)?.closest('input,textarea,select,[contenteditable=true]') &&
        !(mod && k === 'k')
      )
        return
      const target = nav.find((item) => item[3] === k)
      if (mod && k === 'k') open({ type: 'commands' })
      else if (mod && k === 'n') open({ type: 'create' })
      else if (mod && k === 'l') open({ type: 'link' })
      else if (mod && k === '\\') collapse()
      else if (mod && target) go(target[0])
      else if (e.altKey && k === 'arrowleft') step(-1)
      else if (e.altKey && k === 'arrowright') step(1)
      else if (k === '?' && !mod) open({ type: 'shortcuts' })
      else if (k === 'escape' && selected) go('workspaces')
      else return
      e.preventDefault()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [collapse, step, go, linkRequest, panel, selected])
  if (!data)
    return (
      <div className="boot" data-tauri-drag-region>
        <img src={logo} width="42" alt="Elsewhere" />
        {failed ? (
          <>
            <h2>Desktop connection unavailable</h2>
            <p>{failed}</p>
            <button onClick={refresh}>Try again</button>
          </>
        ) : (
          <Spinner />
        )}
      </div>
    )
  const pageName = nav.find((n) => n[0] === page)?.[1]
  return (
    <Context.Provider value={{ data, go, page, selected, open, toast, act, refresh }}>
      <div className="shell">
        <SideNav compact={collapsed} />
        <div className="body">
          <div className="titlebar" data-tauri-drag-region>
            <button
              className="icon"
              aria-label="Toggle sidebar"
              aria-expanded={!collapsed}
              title={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
              onClick={collapse}
            >
              <Sidebar />
            </button>
            <button
              className="icon"
              aria-label="Go back"
              title="Back"
              onClick={() => step(-1)}
              disabled={!history.index}
            >
              <ArrowLeft />
            </button>
            <button
              className="icon"
              aria-label="Go forward"
              title="Forward"
              onClick={() => step(1)}
              disabled={history.index === history.path.length - 1}
            >
              <ArrowRight />
            </button>
            <div className="crumbs" data-tauri-drag-region>
              {current ? (
                <>
                  <button className="text" onClick={() => go(page)}>
                    {pageName}
                  </button>
                  <ChevronRight />
                  <strong>{current.name}</strong>
                </>
              ) : (
                <strong>{pageName}</strong>
              )}
            </div>
            {data.device.os === 'windows' && <WindowControls />}
          </div>
          <main key={page + selected}>
            <div className="content">
              {failed && (
                <p role="alert" className="problem">
                  {failed}
                </p>
              )}
              {page === 'workspaces' && <Workspaces />}
              {page === 'computers' && <Computers onReview={() => setDismissed('')} />}
              {page === 'activity' && <ActivityPage workspace={current?.id ?? ''} />}
              {page === 'settings' && <SettingsPage onEditing={setEditing} />}
            </div>
          </main>
          <footer>
            <button onClick={() => go('settings')} title="Connection settings">
              <Lock />
              {data.relaysActive ? 'Internet & direct' : 'Direct connections'}
              <i />
              Encrypted
            </button>
            <button onClick={() => open({ type: 'guide' })}>
              <Help />
              How to sync
            </button>
            <button onClick={() => open({ type: 'shortcuts' })}>
              <Keyboard />
              Keyboard shortcuts<Key>?</Key>
            </button>
          </footer>
        </div>
      </div>
      {!linkRequest && panel?.type === 'commands' ? (
        <CommandMenu collapse={collapse} />
      ) : !linkRequest && panel?.type === 'shortcuts' ? (
        <Shortcuts />
      ) : (
        <Panels
          key={panel?.type ?? 'closed'}
          panel={panel}
          incoming={linkRequest}
          dismissLink={() => {
            setDismissed(data.incoming?.check ?? '')
            open(null)
          }}
        />
      )}
      {note && (
        <div className={'toast ' + (note.error ? 'bad' : '')} role="status">
          {note.error ? <CircleAlert /> : <Check />}
          <span>{note.message}</span>
          <button className="icon" aria-label="Dismiss" onClick={() => notify(null)}>
            <X />
          </button>
        </div>
      )}
    </Context.Provider>
  )
}
createRoot(document.getElementById('root')!).render(
  <IconContext.Provider value={{ size: 18 }}>
    <App />
  </IconContext.Provider>,
)
