import { useEffect, useState } from 'react'
import { getVersion } from '@tauri-apps/api/app'
import { listen } from '@tauri-apps/api/event'
import {
  ArrowDownToLine,
  Check,
  CircleAlert,
  Clock3,
  Folder,
  HardDrive,
  Link2,
  Monitor,
  Paste,
  Pencil,
  Search,
  Server,
  Plus,
  Trash2,
  Unlink,
} from './icons'
import { DeviceShares } from './Folders'
import { api, platform, quantity, time, type Activity, type Settings } from './api'
import { Computer, Field, Hint, Spinner, Status, useApp } from './ui'

export function Computers({ onReview }: { onReview: () => void }) {
  const { data, open, go } = useApp()
  return (
    <>
      <header className="computers-header">
        <h1>Computers</h1>
        <div className="tools">
          <button onClick={() => open({ type: 'paste' })}>
            <Paste />
            Enter a code
          </button>
          <button onClick={() => open({ type: 'linkServer' })}>
            <Server />
            Link a server
          </button>
          <button className="primary" onClick={() => open({ type: 'link' })}>
            <Link2 />
            Link a computer
          </button>
        </div>
      </header>
      {data.incoming && (
        <div className="invite">
          <div className="grow">{data.incoming.name} wants to link.</div>
          <button onClick={onReview}>Review</button>
        </div>
      )}
      {data.invitations.map((inv) => (
        <div className="invite" key={inv.id}>
          <Folder />
          <div className="grow">
            <strong>{inv.name}</strong>
            <p>
              {inv.members.find((d) => d.id === inv.owner)?.name} invited you. Choose a folder here to start
              syncing.
            </p>
          </div>
          <button className="primary" onClick={() => open({ type: 'join', id: inv.id })}>
            Choose folder
          </button>
        </div>
      ))}
      <div className="section-label">This computer</div>
      <section className="group">
        <div className="device row">
          <span className="tile">
            <Computer os={data.device.os} />
          </span>
          <div className="grow">
            <strong>{data.device.name}</strong>
            <p>
              {platform(data.device.os)} · {quantity(data.workspaces.length, 'workspace')}
            </p>
          </div>
          <button className="text" onClick={() => go('settings')}>
            <Pencil />
            Edit
          </button>
        </div>
      </section>
      <div className="section-label">Linked computers</div>
      {data.devices.length ? (
        <section className="device-list">
          {data.devices.map((d) => {
            const spaces = data.workspaces.filter((w) => !w.revoked && w.members.some((m) => m.id === d.id))
            return (
              <article className="computer-section" key={d.id}>
                <div className="device row">
                  <span className="tile neutral">
                    <Computer os={d.os} />
                  </span>
                  <div className="grow">
                    <strong title={d.name}>{d.name}</strong>
                    <p>
                      {platform(d.os)} · {quantity(spaces.length, 'workspace')}
                      {!d.paired ? ' · Via workspace' : ''}
                    </p>
                    {!d.online && (
                      <p className="micro">
                        {d.lastSeen ? 'Last seen ' + time(d.lastSeen) : 'Waiting for connection'}
                      </p>
                    )}
                  </div>
                  <Status value={d.online ? 'online' : 'offline'} />
                  {d.paired && (
                    <button onClick={() => open({ type: 'share', peer: d.id })}>
                      <Plus />
                      Share folder
                    </button>
                  )}
                  {d.paired && (
                    <button
                      className="icon danger"
                      title="Unlink computer"
                      aria-label={'Unlink ' + d.name}
                      onClick={() =>
                        open({
                          type: 'confirm',
                          title: 'Unlink ' + d.name + '?',
                          body: 'This removes the computer from your workspaces. Shared workspaces you joined together will stop syncing here. Existing files stay on each computer.',
                          button: 'Unlink computer',
                          action: { type: 'unlink', id: d.id },
                        })
                      }
                    >
                      <Unlink />
                    </button>
                  )}
                </div>
                {spaces.length ? (
                  <DeviceShares device={d} spaces={spaces} />
                ) : (
                  <p className="nothing-shared">
                    No folders shared yet.{' '}
                    {d.paired && 'Choose Share folder to select a folder on this computer.'}
                  </p>
                )}
              </article>
            )
          })}
        </section>
      ) : (
        <section className="compact-empty">
          <span className="tile big">
            <Monitor />
          </span>
          <h3>No other computers yet</h3>
          <p>Link a computer once, then choose which workspaces to share with it.</p>
        </section>
      )}
    </>
  )
}

const eventIcons: Record<string, typeof Check> = {
  local: HardDrive,
  ready: Check,
  device: Monitor,
  workspace: Folder,
  received: ArrowDownToLine,
}
export function Timeline({
  events,
  compact = false,
  groupDates = false,
}: {
  events: Activity[]
  compact?: boolean
  groupDates?: boolean
}) {
  const { data, go } = useApp()
  let previous = ''
  return (
    <section className={'timeline' + (compact ? ' compact' : '')}>
      {events.map((a) => {
        const Icon = eventIcons[a.kind] ?? CircleAlert
        const w = data.workspaces.find((w) => w.id === a.space)
        const timestamp = new Date(a.at * 1000)
        const today = new Date().toDateString() === timestamp.toDateString()
        const day = today
          ? 'Today'
          : timestamp.toLocaleDateString(undefined, {
              weekday: 'long',
              month: 'short',
              day: 'numeric',
              year: 'numeric',
            })
        const label = groupDates && previous !== day
        previous = day
        return (
          <div className="entry" key={a.id}>
            {label && <h3 className="day">{day}</h3>}
            <div className={'event ' + a.kind}>
              <span className="event-icon">
                <Icon />
              </span>
              <div className="grow">
                <p>{a.message}</p>
                {!compact &&
                  (w ? (
                    <button
                      className="event-space"
                      title={'Open ' + w.name}
                      onClick={() => go('workspaces', w.id)}
                    >
                      {w.name}
                    </button>
                  ) : (
                    <small>{a.space ? 'Unlinked workspace' : 'Elsewhere'}</small>
                  ))}
              </div>
              <time dateTime={timestamp.toISOString()} title={time(a.at)}>
                {today || groupDates
                  ? timestamp.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })
                  : time(a.at)}
              </time>
            </div>
          </div>
        )
      })}
    </section>
  )
}
export function ActivityPage({ workspace }: { workspace: string }) {
  const { data, open, go } = useApp()
  const [query, search] = useState('')
  const list = data.activity.filter(
    (a) =>
      (!workspace || a.space === workspace) && a.message.toLowerCase().includes(query.trim().toLowerCase()),
  )
  return (
    <>
      <header>
        <h1>Activity</h1>
        {data.activity.length > 0 && (
          <div className="tools">
            <label className="filter">
              <Search />
              <input
                type="search"
                aria-label="Search activity"
                placeholder="Search activity"
                value={query}
                onChange={(e) => search(e.target.value)}
              />
            </label>
            <select
              value={workspace}
              onChange={(e) => go('activity', e.currentTarget.value || undefined)}
              aria-label="Filter activity"
            >
              <option value="">All workspaces</option>
              {data.workspaces.map((w) => (
                <option key={w.id} value={w.id}>
                  {w.name}
                </option>
              ))}
            </select>
            <button
              className="icon"
              title="Clear all activity"
              aria-label="Clear all activity"
              onClick={() =>
                open({
                  type: 'confirm',
                  title: 'Clear all activity?',
                  body: 'This clears local history across all workspaces, including hidden results. Files, recovery copies and workspaces stay in place.',
                  button: 'Clear all activity',
                  action: { type: 'clearActivity' },
                })
              }
            >
              <Trash2 />
            </button>
          </div>
        )}
      </header>
      {!list.length ? (
        <section className="compact-empty">
          <span className="tile big">
            <Clock3 />
          </span>
          {data.activity.length ? (
            <>
              <h3>No matching activity</h3>
              <button
                onClick={() => {
                  go('activity')
                  search('')
                }}
              >
                Clear filters
              </button>
            </>
          ) : (
            <>
              <h3>No activity yet</h3>
              <p>Workspace changes and connection requests will appear here.</p>
            </>
          )}
        </section>
      ) : (
        <Timeline events={list} groupDates compact={!!workspace} />
      )}
    </>
  )
}

function Switch({
  name,
  detail,
  on,
  toggle,
}: {
  name: string
  detail: string
  on: boolean
  toggle: () => void
}) {
  return (
    <label className="setting">
      <span>
        <strong>{name}</strong>
        <small>{detail}</small>
      </span>
      <input type="checkbox" role="switch" aria-label={name} checked={on} onChange={toggle} />
    </label>
  )
}
export function SettingsPage({ onEditing }: { onEditing: (dirty: boolean) => void }) {
  const { data, act, toast } = useApp()
  const [draft, edit] = useState<Settings>(data.settings)
  const [pending, busy] = useState(false)
  const [startupWarning, setStartupWarning] = useState<string | null>(null)
  const [version, setVersion] = useState('')
  const [updateStatus, setUpdateStatus] = useState('')
  useEffect(() => {
    void getVersion().then(setVersion)
    const sub = listen<string>('update-status', (e) => setUpdateStatus(e.payload))
    void api.updateStatus().then(setUpdateStatus)
    return () => {
      void sub.then((off) => off())
    }
  }, [])
  useEffect(() => {
    let active = true
    const check = () => {
      void api
        .startupWarning()
        .then((warning) => {
          if (active) setStartupWarning(warning)
        })
        .catch((error) => {
          if (active) setStartupWarning(String(error))
        })
    }
    if (data.settings.startAtLogin) {
      check()
      window.addEventListener('focus', check)
    }
    return () => {
      active = false
      window.removeEventListener('focus', check)
    }
  }, [data.settings.startAtLogin])
  const dirty = JSON.stringify(data.settings) !== JSON.stringify(draft)
  useEffect(() => {
    onEditing(dirty || pending)
    return () => onEditing(false)
  }, [dirty, pending, onEditing])
  const submit = async () => {
    busy(true)
    const settings = { ...draft, name: draft.name.trim() }
    if (await act({ type: 'settings', settings }, 'Settings saved')) edit(settings)
    busy(false)
  }
  useEffect(() => {
    const save = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        event.key.toLowerCase() === 's' &&
        !document.querySelector('dialog[open]')
      ) {
        event.preventDefault()
        if (!pending && dirty && draft.name.trim()) void submit()
      }
    }
    window.addEventListener('keydown', save)
    return () => window.removeEventListener('keydown', save)
  })
  return (
    <>
      <header>
        <h1>Settings</h1>
        <div className="tools">
          {dirty && (
            <button className="text" disabled={pending} onClick={() => edit(data.settings)}>
              Reset
            </button>
          )}
          <button className="primary" disabled={pending || !dirty || !draft.name.trim()} onClick={submit}>
            {pending ? <Spinner /> : <Check />}Save changes
          </button>
        </div>
      </header>
      {data.settings.relays !== data.relaysActive && (
        <Hint kind="warn">
          Restart to apply your connection settings.{' '}
          <button className="link" onClick={() => api.restart().catch((e) => toast(String(e), true))}>
            Restart Elsewhere
          </button>
        </Hint>
      )}
      <div className="section-label">This computer</div>
      <section className="group settings">
        <Field label="Computer name">
          <input
            value={draft.name}
            maxLength={64}
            onChange={(e) => edit({ ...draft, name: e.target.value })}
          />
        </Field>
        <div className="setting">
          <span>
            <strong>Transfer mode</strong>
            <small>Control simultaneous large downloads and disk activity.</small>
          </span>
          <select
            aria-label="Transfer mode"
            value={draft.power}
            onChange={(e) => edit({ ...draft, power: e.target.value as Settings['power'] })}
          >
            <option value="balanced">Balanced</option>
            <option value="fast">Performance</option>
            <option value="saver">Battery saver</option>
          </select>
        </div>
        <Switch
          name="Internet discovery and relays"
          detail="For computers on different networks, turn this on and restart both apps. Iroh sees connection details, but files stay encrypted. A reachable VPS works without this."
          on={draft.relays}
          toggle={() => edit({ ...draft, relays: !draft.relays })}
        />
      </section>
      <div className="section-label">Desktop</div>
      <section className="group settings">
        <Switch
          name="Start Elsewhere at login"
          detail={
            draft.tray ? 'Start syncing in the tray when you sign in.' : 'Open Elsewhere when you sign in.'
          }
          on={draft.startAtLogin}
          toggle={() => edit({ ...draft, startAtLogin: !draft.startAtLogin })}
        />
        <Switch
          name="Automatic updates"
          detail="Check for updates each time you open Elsewhere. Install signed updates when sync is idle and the window is minimized or in the tray."
          on={draft.autoUpdate}
          toggle={() => edit({ ...draft, autoUpdate: !draft.autoUpdate })}
        />
        <Switch
          name="Desktop notifications"
          detail="Get link requests, warnings and alerts you request."
          on={draft.notifications}
          toggle={() => edit({ ...draft, notifications: !draft.notifications })}
        />
        <Switch
          name="Keep running in the tray"
          detail="Continue syncing when you close the main window."
          on={draft.tray}
          toggle={() => edit({ ...draft, tray: !draft.tray })}
        />
      </section>
      {data.settings.startAtLogin && draft.startAtLogin && startupWarning && (
        <Hint kind="warn">{startupWarning}</Hint>
      )}
      <div className="about" role="status">
        Elsewhere {version} · {data.settings.autoUpdate ? updateStatus : 'Automatic updates are off'}
      </div>
    </>
  )
}
