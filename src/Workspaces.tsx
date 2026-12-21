import { useState } from 'react'
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Bell,
  BellRing,
  ChevronRight,
  FileSliders,
  FolderPlus,
  History,
  Link2,
  Pause,
  Paste,
  Play,
  Plus,
  RefreshCw,
  Search,
  Server,
  Unlink,
  UserRoundPlus,
  type Icon,
} from './icons'
import { Computer, Hint, Status, useApp } from './ui'
import { quantity, size, type Workspace } from './api'
import { FolderArt } from './artwork'
import { Key } from './Commands'
import { FolderMap } from './Folders'
import { Timeline } from './Pages'

function Setup() {
  const { open, data } = useApp()
  const linked = data.devices.filter((d) => d.paired)
  type Start = {
    type: 'link' | 'paste' | 'create' | 'linkServer'
    name: string
    detail: string
    Icon: Icon
    keys?: string
  }
  const link: Start = {
    type: 'link',
    name: 'Link a computer',
    detail: 'Get a code here, then enter it on your other computer.',
    Icon: Link2,
    keys: 'Ctrl L',
  }
  const paste: Start = {
    type: 'paste',
    name: 'Enter a code',
    detail: 'Use a code from another computer or accept a server link.',
    Icon: Paste,
  }
  const create: Start = {
    type: 'create',
    name: 'New workspace',
    detail: linked.length
      ? 'Choose a folder and invite linked computers.'
      : 'Choose a folder now and link computers later.',
    Icon: FolderPlus,
    keys: 'Ctrl N',
  }
  const server: Start = {
    type: 'linkServer',
    name: 'Link a server',
    detail: 'Connect a VPS or home server using its terminal.',
    Icon: Server,
  }
  const actions = linked.length ? [create, link, server, paste] : [link, paste, server, create]
  return (
    <section className="setup">
      <div className="intro">
        <div>
          <h1>{linked.length ? 'Create a workspace' : 'Sync your first folder'}</h1>
          <p>
            {linked.length
              ? quantity(linked.length, 'computer') +
                ' linked. A workspace keeps one folder on each device in sync.'
              : 'First link a computer or server. Then choose one folder on each device.'}
          </p>
        </div>
        <div className="illustration">
          <FolderArt />
        </div>
      </div>
      <div className="start-list">
        {actions.map(({ type, name, detail, Icon, keys }) => (
          <button
            key={type}
            className={'start-option start-' + type}
            aria-label={name}
            aria-describedby={'setup-' + type}
            onClick={() => open({ type })}
          >
            <span className="start-icon">
              <Icon weight="duotone" />
            </span>
            <span className="grow">
              <strong>{name}</strong>
              <small id={'setup-' + type}>{detail}</small>
            </span>
            {keys && <Key>{keys}</Key>}
            <ArrowRight className="forward" />
          </button>
        ))}
      </div>
    </section>
  )
}

export function Workspaces() {
  const { data, open, act, selected } = useApp()
  const { workspaces, invitations } = data
  const [search, filter] = useState('')
  const ws = workspaces.find((w) => w.id === selected)
  if (ws) return <WorkspaceDetails ws={ws} />
  if (!workspaces.length && !invitations.length) return <Setup />
  const visible = workspaces.filter((w) =>
    [w.name, w.path, ...w.members.flatMap((m) => [m.name, m.folder])]
      .join(' ')
      .toLowerCase()
      .includes(search.trim().toLowerCase()),
  )
  return (
    <>
      <header>
        <h1>Workspaces</h1>
        <div className="tools">
          {(workspaces.length > 4 || search) && (
            <label className="filter">
              <Search />
              <input
                type="search"
                aria-label="Filter workspaces"
                placeholder="Filter…"
                value={search}
                onChange={(e) => filter(e.target.value)}
              />
            </label>
          )}
          <button className="primary" onClick={() => open({ type: 'create' })}>
            <Plus />
            New workspace
          </button>
        </div>
      </header>
      {invitations.map((inv) => (
        <div className="invite" key={inv.id}>
          <FolderArt small />
          <div className="grow">
            <strong>{inv.name}</strong>
            <p>
              {inv.members.find((d) => d.id === inv.owner)?.name} invited you. Choose a folder here to accept
              and sync both ways.
            </p>
          </div>
          <button className="text" onClick={() => act({ type: 'dismiss', id: inv.id })}>
            Decline
          </button>
          <button className="primary" onClick={() => open({ type: 'join', id: inv.id })}>
            Choose folder
          </button>
        </div>
      ))}
      {visible.length > 0 ? (
        <section className="workspace-list">
          {visible.map((w) => (
            <WorkspaceRow key={w.id} ws={w} />
          ))}
        </section>
      ) : (
        !!search && (
          <div className="no-results">
            No workspaces match “{search}”<button onClick={() => filter('')}>Clear filter</button>
          </div>
        )
      )}
    </>
  )
}

function Issues({ ws }: { ws: Workspace }) {
  const { open, act } = useApp()
  const { id } = ws
  if (!ws.revoked && (ws.paused || !(ws.deletions || ws.review || ws.problem || ws.warning))) return null
  return (
    <Hint kind="warn">
      {ws.revoked ? (
        'Access was removed. Local files are unchanged.'
      ) : ws.deletions ? (
        <>
          {quantity(ws.deletions.count, 'deletion')} on hold.{' '}
          <button className="link" onClick={() => open({ type: 'deleteReview', id })}>
            Review deletions
          </button>
        </>
      ) : ws.review ? (
        <>
          New ignore rules need your approval.{' '}
          <button className="link" onClick={() => open({ type: 'ruleReview', id })}>
            Review rules
          </button>
        </>
      ) : (
        <>
          {ws.problem || ws.warning}{' '}
          <button className="link" onClick={() => act({ type: 'rescan', id }, 'Checking folder…')}>
            Try again
          </button>
        </>
      )}
    </Hint>
  )
}

function Progress({ ws, all = false }: { ws: Workspace; all?: boolean }) {
  if (!ws.transfers.length || ws.paused || ws.revoked) return null
  return (
    <div className="progress">
      {ws.transfers.slice(0, all ? undefined : 1).map((t) => {
        const name = ws.members.find((m) => m.id === t.peer)?.name
        const direction = (t.sending ? 'Sending to ' : 'Receiving from ') + (name ?? 'another computer')
        return (
          <div className="transfer" key={t.peer + t.path + t.sending}>
            <div>
              {t.sending ? <ArrowUp /> : <ArrowDown />}
              <span title={t.path}>{t.path}</span>
              <small>
                {size(t.done)} / {size(t.total)}
              </small>
              <strong>{Math.floor((100 * t.done) / (t.total || 1))}%</strong>
            </div>
            <progress aria-label={direction + ' · ' + t.path} max={t.total || 1} value={t.done} />
            <div>
              <span title={direction}>
                {direction}
                {!all && ws.transfers.length > 1 ? ' · +' + (ws.transfers.length - 1) : ''}
              </span>
              {t.bytesPerSecond > 0 && <small>{size(t.bytesPerSecond)}/s</small>}
            </div>
          </div>
        )
      })}
    </div>
  )
}

function PauseButton({ ws }: { ws: Workspace }) {
  const { act } = useApp()
  const label = ws.paused ? 'Resume' : 'Pause'
  if (ws.revoked) return null
  return (
    <button
      title={label + ' syncing'}
      aria-label={label}
      onClick={() => act({ type: 'pause', id: ws.id, paused: !ws.paused })}
    >
      {ws.paused ? <Play weight="fill" /> : <Pause weight="fill" />}
      {label}
    </button>
  )
}

function NextStep({ ws, detail = false }: { ws: Workspace; detail?: boolean }) {
  const { data, open, go } = useApp()
  if (ws.revoked || ws.paused || ws.problem || ws.review || ws.deletions) return null
  const owner = ws.owner === data.device.id
  const offline = ws.members.find((m) => m.state === 'offline')
  const paired = data.devices.some((d) => d.paired)
  if (owner && !ws.members.length)
    return (
      <div className="next-step">
        <Link2 size={20} />
        <div className="grow">
          <strong>This folder is only on this computer</strong>
          <p>
            {paired
              ? 'Select a linked computer or server to share this folder.'
              : 'Connect another device before sharing this folder.'}
          </p>
        </div>
        <button
          className="primary"
          onClick={() => open(paired ? { type: 'members', id: ws.id } : { type: 'link' })}
        >
          {paired ? 'Add devices' : 'Link a device'}
          <ArrowRight />
        </button>
      </div>
    )
  if (!detail || !offline) return null
  return (
    <div className="next-step">
      <Computer os={offline.os} size={20} />
      <div className="grow">
        <strong>{offline.name} is offline</strong>
        <p>
          {offline.os === 'server'
            ? 'Check the server is running and its UDP port is reachable. Sync resumes when it reconnects.'
            : 'Open Elsewhere there. On different networks, enable Internet discovery and relays on both computers and restart both apps.'}
        </p>
      </div>
      <button onClick={() => (offline.os === 'server' ? open({ type: 'guide' }) : go('settings'))}>
        {offline.os === 'server' ? 'Get help' : 'Settings'}
      </button>
    </div>
  )
}

function ScanStatus({ ws }: { ws: Workspace }) {
  if (ws.state !== 'indexing' || !ws.scanChecked) return null
  return (
    <p className="micro scan-status">
      {quantity(ws.scanChecked, 'item')} checked on this computer. You can keep using Elsewhere.
    </p>
  )
}

function WorkspaceRow({ ws }: { ws: Workspace }) {
  const { go } = useApp()
  return (
    <article className={'workspace ' + ws.state}>
      <div className="workspace-main">
        <FolderArt small />
        <div className="grow">
          <strong title={ws.name}>{ws.name}</strong>
          <small>
            {quantity(ws.files, 'file')} · {size(ws.bytes)}
          </small>
        </div>
        {ws.state !== 'invited' && <Status value={ws.state} />}
        {ws.paused && <PauseButton ws={ws} />}
        <button aria-label={'Details for ' + ws.name} onClick={() => go('workspaces', ws.id)}>
          Details
          <ChevronRight />
        </button>
      </div>
      <Issues ws={ws} />
      <ScanStatus ws={ws} />
      <NextStep ws={ws} />
      <Progress ws={ws} />
      <FolderMap ws={ws} />
    </article>
  )
}

function WorkspaceDetails({ ws }: { ws: Workspace }) {
  const { data, act, open, go } = useApp()
  const { id } = ws
  const owner = ws.owner === data.device.id
  const chosen = ws.members.find((m) => m.id === ws.notifyPeer)
  const activity = data.activity.filter((a) => a.space === id)
  const paired = data.devices.some((d) => d.paired)
  return (
    <>
      <header className="detail-head">
        <FolderArt small />
        <div className="grow">
          <h1 title={ws.name}>{ws.name}</h1>
          <Status value={ws.state} />
        </div>
        <PauseButton ws={ws} />
        {owner && !ws.revoked && (
          <button
            className={ws.state === 'invited' ? '' : 'primary'}
            onClick={() => open(paired ? { type: 'members', id } : { type: 'link' })}
          >
            <UserRoundPlus />
            {paired ? 'Manage computers' : 'Link a computer'}
          </button>
        )}
      </header>
      <Issues ws={ws} />
      <ScanStatus ws={ws} />
      <NextStep ws={ws} detail />
      <Progress ws={ws} all />
      <div className="local-folder">
        <p>
          {quantity(ws.files, 'file')}
          <i />
          {size(ws.bytes)}
          {ws.skipped > 0 && (
            <>
              <i />
              <button
                className="skipped-count"
                onClick={() => open({ type: 'skipped', id })}
                title="See skipped items"
              >
                {ws.skipped.toLocaleString()} skipped
                <ChevronRight />
              </button>
            </>
          )}
        </p>
      </div>
      <section className="group">
        <FolderMap ws={ws} />
      </section>
      <details className="more-tools">
        <summary>Sync options and recovery</summary>
        <div className="tools ws-tools">
          {ws.members.length > 0 && !ws.revoked && (
            <button disabled={ws.paused} onClick={() => open({ type: 'destination', id })}>
              {chosen ? <BellRing /> : <Bell />}
              <span>{chosen ? 'Alert for ' + chosen.name : 'Notify when ready'}</span>
            </button>
          )}
          <button disabled={ws.paused || ws.revoked} onClick={() => open({ type: 'rules', id })}>
            <FileSliders />
            Ignore rules
          </button>
          <button
            onClick={() => act({ type: 'folder', id, recovery: true })}
            title="Open saved copies of replaced or deleted files"
          >
            <History />
            Recovery
          </button>
          <button
            disabled={ws.paused || ws.revoked || ws.scanning}
            onClick={() => act({ type: 'rescan', id }, 'Checking folder…')}
          >
            <RefreshCw />
            Rescan
          </button>
        </div>
        <p className="micro">
          Ignore rules skip files on every device. Recovery opens saved copies on this computer. Rescan checks
          for changes now.
        </p>
      </details>
      {!!activity.length && (
        <>
          <div className="section-label">
            Recent activity
            <button className="text" onClick={() => go('activity', id)}>
              View all
              <ChevronRight />
            </button>
          </div>
          <Timeline events={activity.slice(0, 3)} compact />
        </>
      )}
      <div className="leave">
        <button
          className="text danger"
          onClick={() =>
            open({
              type: 'confirm',
              title: 'Unlink ' + ws.name + '?',
              body: owner
                ? 'This ends the workspace for all members when they reconnect. All local folders and recovery files are kept.'
                : 'This computer will stop syncing this workspace. Its local folder and recovery files are kept.',
              button: 'Unlink workspace',
              action: { type: 'leave', id },
            })
          }
        >
          <Unlink />
          Unlink workspace
        </button>
      </div>
    </>
  )
}
