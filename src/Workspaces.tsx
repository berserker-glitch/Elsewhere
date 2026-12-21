import { useState } from 'react'
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Bell,
  BellRing,
  ChevronRight,
  Copy,
  FileSliders,
  FolderOpen,
  FolderPlus,
  History,
  Link2,
  Pause,
  Paste,
  Play,
  Plus,
  RefreshCw,
  Search,
  Unlink,
  UserRoundPlus,
  type Icon,
} from './icons'
import { Computer, Hint, Status, useApp } from './ui'
import { platform, quantity, size, type Workspace } from './api'
import { FolderArt } from './artwork'
import { Key } from './Commands'
import { Timeline } from './Pages'

function Setup() {
  const { open, data } = useApp()
  const linked = data.devices.filter((d) => d.paired)
  type Start = {
    type: 'link' | 'paste' | 'create'
    name: string
    detail: string
    Icon: Icon
    keys?: string
  }
  const link: Start = {
    type: 'link',
    name: 'Link a computer',
    detail: 'Create a private code to use on your other computer.',
    Icon: Link2,
    keys: 'Ctrl L',
  }
  const paste: Start = {
    type: 'paste',
    name: 'Enter a code',
    detail: 'Use a link code you already have.',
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
  const actions = linked.length ? [create, link, paste] : [link, paste, create]
  return (
    <section className="setup">
      <div className="intro">
        <div>
          <h1>{linked.length ? 'Create a workspace' : 'Sync your first folder'}</h1>
          <p>
            {linked.length
              ? quantity(linked.length, 'computer') +
                ' linked. Choose a folder here, then pick its match on each computer.'
              : 'Link your computers and choose one folder on each. Changes sync both ways.'}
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
  const { data, open, act, selected, go } = useApp()
  const { workspaces, invitations } = data
  const [search, filter] = useState('')
  const ws = workspaces.find((w) => w.id === selected)
  if (ws) return <WorkspaceDetails ws={ws} />
  if (!workspaces.length && !invitations.length) return <Setup />
  const visible = workspaces.filter((w) =>
    [w.name, w.path, ...w.members.map((m) => m.name)]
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
            <p>{inv.members.find((d) => d.id === inv.owner)?.name} invited you to sync this workspace.</p>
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
        <section className="workspace-list group">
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
      {!!data.activity.length && !search && workspaces.length <= 4 && (
        <>
          <div className="section-label">
            Recent activity
            <button className="text" onClick={() => go('activity')}>
              View all
              <ChevronRight />
            </button>
          </div>
          <Timeline events={data.activity.slice(0, 4)} />
        </>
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

function PauseButton({ ws, icon = false }: { ws: Workspace; icon?: boolean }) {
  const { act } = useApp()
  const label = ws.paused ? 'Resume' : 'Pause'
  if (ws.revoked) return null
  return (
    <button
      className={icon ? 'icon' : ''}
      title={label + ' syncing'}
      aria-label={label}
      onClick={() => act({ type: 'pause', id: ws.id, paused: !ws.paused })}
    >
      {ws.paused ? <Play weight="fill" /> : <Pause weight="fill" />}
      {!icon && label}
    </button>
  )
}

function WorkspaceRow({ ws }: { ws: Workspace }) {
  const { act, go } = useApp()
  const { id } = ws
  const current = ws.members.filter((m) => m.state === 'synced').length
  const peerSummary =
    ws.members.length === 1
      ? ws.members[0].name
      : ws.paused || ws.revoked
        ? quantity(ws.members.length + 1, 'computer')
        : ws.members.length
          ? current === ws.members.length
            ? quantity(ws.members.length, 'other computer')
            : current + ' of ' + ws.members.length + ' up to date'
          : 'No other computers'
  return (
    <div className={'workspace ' + ws.state}>
      <div className="workspace-main">
        <button
          className="workspace-toggle"
          aria-label={'Details for ' + ws.name}
          onClick={() => go('workspaces', id)}
        >
          <FolderArt small />
          <span className="grow">
            <strong title={ws.name}>{ws.name}</strong>
            <small title={ws.path}>
              {quantity(ws.files, 'file')} · {size(ws.bytes)}
            </small>
          </span>
          <span className="row-summary">
            <Status value={ws.state} />
            <small title={ws.members.map((m) => m.name).join(', ')}>{peerSummary}</small>
          </span>
        </button>
        <div className="row-actions">
          <button
            className="icon"
            aria-label={'Open ' + ws.name + ' folder'}
            title={ws.path}
            onClick={() => act({ type: 'folder', id, recovery: false })}
          >
            <FolderOpen />
          </button>
          <PauseButton ws={ws} icon />
          <button
            className="icon"
            aria-label={'Manage ' + ws.name}
            title="Workspace details"
            onClick={() => go('workspaces', id)}
          >
            <ChevronRight />
          </button>
        </div>
      </div>
      <Issues ws={ws} />
      <Progress ws={ws} />
    </div>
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
        <button className="primary" onClick={() => act({ type: 'folder', id, recovery: false })}>
          <FolderOpen />
          Open folder
        </button>
      </header>
      <Issues ws={ws} />
      <Progress ws={ws} all />
      <div className="local-folder">
        <div>
          <code title={ws.path}>
            <bdi>{ws.path}</bdi>
          </code>
          <button
            className="icon"
            aria-label="Copy folder path"
            title="Copy folder path"
            onClick={() => act({ type: 'copyPath', id }, 'Folder path copied')}
          >
            <Copy />
          </button>
        </div>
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
      <div className="section-label">
        Computers <span>{ws.members.length + 1}</span>
        {owner && (
          <button className="text" onClick={() => open(paired ? { type: 'members', id } : { type: 'link' })}>
            <UserRoundPlus />
            {paired ? 'Manage computers' : 'Link a computer'}
          </button>
        )}
      </div>
      <section className="group members">
        <div className="member">
          <span className="member-icon">
            <Computer os={data.device.os} size={17} />
          </span>
          <strong title={data.device.name}>{data.device.name}</strong>
          <span className="os-name">{platform(data.device.os)}</span>
          <small>This computer</small>
        </div>
        {ws.members.map((m) => (
          <div className="member" key={m.id}>
            <span className="member-icon">
              <Computer os={m.os} size={17} />
            </span>
            <strong title={m.name}>{m.name}</strong>
            <span className="os-name">{platform(m.os)}</span>
            {owner && m.os === 'server' && !ws.revoked && (
              <button className="text" onClick={() => open({ type: 'server', id, peer: m.id })}>
                <FolderOpen />
                {m.state === 'invited' ? 'Set up folder' : 'Server folder'}
              </button>
            )}
            <Status value={m.state} />
          </div>
        ))}
      </section>
      {owner && !ws.members.length && <p className="micro">Add a computer to start syncing this folder.</p>}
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
