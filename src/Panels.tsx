import { useEffect, useRef, useState, type ReactNode } from 'react'
import {
  Bell,
  Check,
  ChevronRight,
  Copy,
  FolderOpen,
  Link2,
  RefreshCw,
  Lock,
  Paste,
  FolderClosed,
  FileSliders,
  Search,
} from './icons'
import {
  api,
  platform,
  quantity,
  size,
  type Action,
  type Invitation,
  type LinkRequest,
  type Offer,
  type Preview,
  type RuleMatch,
  type ServerFolder,
  type SkipSummary,
  type Workspace,
} from './api'
import { Computer, Dialog, Field, Hint, Spinner, useApp, type Panel } from './ui'

function Submit({
  action,
  children,
  disabled = false,
  danger = false,
  done,
}: {
  action: Action
  children: ReactNode
  disabled?: boolean
  danger?: boolean
  done?: () => void
}) {
  const [pending, busy] = useState(false)
  const [error, fail] = useState('')
  const { refresh, open } = useApp()
  async function run() {
    busy(true)
    fail('')
    try {
      await api.action(action)
      await refresh()
      if (done) done()
      else open(null)
    } catch (e) {
      fail(String(e))
    } finally {
      busy(false)
    }
  }
  return (
    <>
      {error && (
        <div className="form-error" role="alert">
          {error}
        </div>
      )}
      <button
        className={danger ? 'destructive' : 'primary'}
        disabled={disabled || pending}
        aria-busy={pending}
        onClick={run}
      >
        {pending && <Spinner />}
        {children}
      </button>
    </>
  )
}

function LinkDialog({ paste = false }: { paste?: boolean }) {
  const { data, open, refresh, toast } = useApp()
  const [tab, choose] = useState<'send' | 'join'>(paste ? 'join' : 'send')
  const [invite, issued] = useState<Invitation>()
  const [code, write] = useState('')
  const [error, fail] = useState('')
  const [copied, mark] = useState(false)
  const [pending, busy] = useState(false)
  const [now, tick] = useState(Date.now())
  const canceled = useRef(false)
  const left = invite ? Math.max(0, Math.ceil(invite.expiresAt - now / 1000)) : 0
  const generate = async () => {
    fail('')
    mark(false)
    try {
      issued(await api.invitation())
      tick(Date.now())
    } catch (e) {
      fail(String(e))
    }
  }
  useEffect(() => {
    if (tab !== 'send') return
    if (!invite) void generate()
    const t = window.setInterval(() => tick(Date.now()), 1000)
    return () => window.clearInterval(t)
  }, [tab])
  const copy = async () => {
    if (!invite) return
    try {
      await api.copy(invite.code)
      mark(true)
    } catch {
      fail('Open Show code and copy it manually.')
    }
  }
  const join = async () => {
    busy(true)
    fail('')
    canceled.current = false
    try {
      await api.link(code.trim())
      await refresh()
      open(null)
      toast('Computer linked')
    } catch (e) {
      if (canceled.current) {
        open(null)
        toast('Link request canceled')
      } else fail(String(e))
    } finally {
      busy(false)
    }
  }
  const close = () => {
    if (pending) {
      if (data.outgoing && !canceled.current) {
        canceled.current = true
        void api.action({ type: 'cancelLink', check: data.outgoing.check }).catch((e) => {
          canceled.current = false
          fail(String(e))
        })
      }
      return
    }
    if (invite) void api.action({ type: 'cancelInvite' }).catch((e) => toast(String(e), true))
    open(null)
  }
  return (
    <Dialog title="Link a computer" close={close}>
      <div className="tabs">
        <button
          aria-pressed={tab === 'send'}
          disabled={pending}
          onClick={() => {
            choose('send')
            fail('')
          }}
        >
          <Link2 />
          Share a code
        </button>
        <button
          aria-pressed={tab === 'join'}
          disabled={pending}
          onClick={() => {
            if (invite) {
              issued(undefined)
              void api.action({ type: 'cancelInvite' }).catch((e) => fail(String(e)))
            }
            choose('join')
            fail('')
          }}
        >
          <Paste />
          Enter a code
        </button>
      </div>
      {tab === 'send' ? (
        <>
          <p>
            On your other computer, choose <b>Enter a code</b> and paste this private code. Keep this window
            open until you approve.
          </p>
          <div className="private-code">
            <div className="row">
              <span className="tile">
                <Lock />
              </span>
              <div className="grow">
                <strong>Single-use link code</strong>
                <small>
                  {!invite
                    ? 'Generating code…'
                    : left > 0
                      ? 'Expires in ' + Math.floor(left / 60) + ':' + String(left % 60).padStart(2, '0')
                      : 'This code has expired'}
                </small>
              </div>
              <button className="text" onClick={generate}>
                <RefreshCw />
                New code
              </button>
            </div>
            <details>
              <summary>Show code</summary>
              <textarea
                readOnly
                aria-label="Private link code"
                className="code"
                rows={4}
                onFocus={(e) => e.target.select()}
                value={invite?.code ?? ''}
              />
            </details>
          </div>
          {copied && <Hint>Code copied. Only share it with your own computer.</Hint>}
        </>
      ) : data.outgoing ? (
        <Verify request={data.outgoing} waiting />
      ) : (
        <>
          <p>Paste the single-use code from the computer you want to link.</p>
          <textarea
            data-initial-focus
            autoFocus
            aria-label="Link code"
            className="code"
            rows={4}
            placeholder="elsewhere1.…"
            value={code}
            onChange={(e) => write(e.target.value)}
            spellCheck={false}
          />
        </>
      )}
      {!data.relaysActive && !data.outgoing && (
        <p className="micro">
          Use a local network, VPN or reachable Elsewhere server. For other networks, enable Internet
          discovery on both computers.
        </p>
      )}
      {error && <Hint kind="error">{error}</Hint>}
      <div className="dialog-actions">
        <button disabled={pending && !data.outgoing} onClick={close}>
          {pending ? 'Cancel request' : 'Close'}
        </button>
        {tab === 'send' ? (
          <button className="primary" disabled={!left} onClick={copy}>
            {copied ? <Check /> : <Copy />}
            {copied ? 'Copied' : 'Copy code'}
          </button>
        ) : (
          <button className="primary" onClick={join} disabled={pending || !code.trim()}>
            {pending ? <Spinner /> : <Link2 />}
            {pending ? 'Waiting for approval' : 'Request link'}
          </button>
        )}
      </div>
    </Dialog>
  )
}

function Verify({ request, waiting = false }: { request: LinkRequest; waiting?: boolean }) {
  return (
    <>
      <div className="row">
        <span className="tile">
          <Computer os={request.os} />
        </span>
        <div className="grow">
          <strong>{request.name}</strong>
          <p>{platform(request.os)}</p>
        </div>
      </div>
      <p>
        Check that this code matches on both computers.{' '}
        {waiting ? 'Confirm on the other computer.' : 'Only approve a computer you recognize.'}
      </p>
      <div className="proof">{request.check}</div>
    </>
  )
}

function Checklist({ selected, select }: { selected: string[]; select: (value: string[]) => void }) {
  const { data } = useApp()
  const devices = data.devices.filter((d) => d.paired)
  return (
    <div>
      <div className="label">Invite computers</div>
      {devices.length ? (
        <div className="checks">
          {devices.map((d) => (
            <label key={d.id} className="check">
              <input
                type="checkbox"
                checked={selected.includes(d.id)}
                onChange={(e) =>
                  select(e.target.checked ? [...selected, d.id] : selected.filter((id) => id !== d.id))
                }
              />
              <Computer os={d.os} size={17} />
              <strong>{d.name}</strong>
              <small>
                {platform(d.os)} · {d.online ? 'Online' : 'Offline'}
              </small>
            </label>
          ))}
        </div>
      ) : (
        <p className="micro">
          No computers linked yet. You can create the workspace now and invite computers later.
        </p>
      )}
    </div>
  )
}

function SkippedList({ summary }: { summary: SkipSummary }) {
  return (
    <div className="skip-list">
      {summary.skippedSample.map((item) => (
        <div key={item.path}>
          <code>{item.path}</code>
          <span title={item.reason}>{item.reason}</span>
        </div>
      ))}
      {summary.skipped > summary.skippedSample.length && (
        <small>
          Showing {summary.skippedSample.length} of {summary.skipped.toLocaleString()} skipped entries.
        </small>
      )}
    </div>
  )
}

function RuleTester({ text }: { text: string }) {
  const [path, setPath] = useState('')
  const [result, update] = useState<RuleMatch | string | null>(null)
  useEffect(() => {
    update(null)
    if (!path) return
    let active = true
    const timer = window.setTimeout(() => {
      void api
        .testRules(text, path)
        .then((out) => {
          if (active) update(out)
        })
        .catch((err) => {
          if (active) update(String(err))
        })
    }, 200)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [text, path])
  return (
    <div className="rule-tester">
      <label className="filter">
        <Search />
        <input
          type="search"
          spellCheck={false}
          aria-label="Test a path"
          placeholder="Test a path, e.g. build/output.log"
          value={path}
          onChange={(e) => setPath(e.target.value)}
        />
      </label>
      <p aria-live="polite" className="micro">
        {!path ? (
          'Use a relative path. End folder names with a slash.'
        ) : !result ? (
          'Checking draft rules…'
        ) : typeof result === 'string' ? (
          result
        ) : (
          <>
            <b className={result.excluded ? 'excluded' : 'included'}>
              {result.excluded ? 'Excluded' : 'Included'}
            </b>
            {result.pattern ? (
              <>
                {result.line ? ' by line ' + result.line : ' by'} · <code>{result.pattern}</code>
              </>
            ) : path === '.ignore' ? (
              ' · The workspace always shares this file.'
            ) : (
              ' · No rule matches this path.'
            )}
          </>
        )}
      </p>
    </div>
  )
}

function WorkspaceDialog({ invite }: { invite?: Offer }) {
  const { go, open, data } = useApp()
  const [name, rename] = useState(invite?.name ?? '')
  const [path, choose] = useState('')
  const [selected, select] = useState<string[]>([])
  const [preview, review] = useState<Preview>()
  const [pending, busy] = useState(false)
  const [error, fail] = useState('')
  const browse = async () => {
    try {
      const result = await api.choose()
      if (result) {
        choose(result)
        fail('')
        if (!name.trim()) rename(result.split(/[\\/]/).pop()?.slice(0, 64) ?? '')
      }
    } catch (e) {
      fail(String(e))
    }
  }
  const inspect = async () => {
    fail('')
    busy(true)
    try {
      review(await api.preview(path.trim()))
    } catch (e) {
      fail(String(e))
    } finally {
      busy(false)
    }
  }
  const reviewedPath = preview?.path ?? path.trim()
  const action: Action = invite
    ? { type: 'join', id: invite.id, path: reviewedPath }
    : { type: 'create', name: name.trim(), path: reviewedPath, peers: selected }
  const sharingWith = invite?.members ?? data.devices.filter((d) => selected.includes(d.id))
  return (
    <Dialog title={preview ? 'Review workspace' : invite ? 'Join ' + invite.name : 'New workspace'}>
      {!preview ? (
        <>
          {!invite && (
            <Field label="Workspace name">
              <input
                data-initial-focus
                value={name}
                disabled={pending}
                onChange={(e) => rename(e.target.value)}
                maxLength={64}
                placeholder="e.g. Studio"
              />
            </Field>
          )}
          <div>
            <label className="label" htmlFor="local-path">
              Folder on this computer
            </label>
            <div className="path-field">
              <input
                id="local-path"
                data-initial-focus={invite ? '' : undefined}
                disabled={pending}
                placeholder="Enter a local folder path"
                value={path}
                onChange={(e) => choose(e.target.value)}
                spellCheck={false}
              />
              <button disabled={pending} onClick={browse}>
                <FolderOpen />
                Browse
              </button>
            </div>
            <p className="micro">Select one local folder. Changes will sync in both directions.</p>
          </div>
          {invite ? (
            <Hint>
              Share with {invite.members.map((d) => d.name).join(', ')}. Each computer uses its own folder.
            </Hint>
          ) : (
            <Checklist selected={selected} select={select} />
          )}
          {pending && <p className="micro">Checking this folder and its ignore rules…</p>}
          {error && <Hint kind="error">{error}</Hint>}
          <div className="dialog-actions">
            <button onClick={() => open(null)}>Cancel</button>
            <button className="primary" onClick={inspect} disabled={!name.trim() || !path.trim() || pending}>
              {pending ? <Spinner /> : 'Review folder'}
              {!pending && <ChevronRight />}
            </button>
          </div>
        </>
      ) : (
        <>
          <section className="review">
            <strong>
              <FolderClosed weight="duotone" />
              {name}
            </strong>
            <code>{preview.path}</code>
            <div>
              {quantity(preview.files, 'file')} · {quantity(preview.folders, 'folder')} ·{' '}
              {size(preview.bytes)}
            </div>
            {preview.skipped > 0 && (
              <details>
                <summary>{quantity(preview.skipped, 'item')} skipped</summary>
                <SkippedList summary={preview} />
              </details>
            )}
          </section>
          {preview.rules && (
            <details>
              <summary>Local .ignore rules</summary>
              <pre>{preview.rules}</pre>
            </details>
          )}
          {!!sharingWith.length && (
            <div className="review-devices">
              <div className="label">{invite ? 'Sharing with' : 'Inviting'}</div>
              {sharingWith.map((d) => (
                <span key={d.id}>
                  <Computer os={d.os} size={15} />
                  {d.name}
                </span>
              ))}
            </div>
          )}
          {invite ? (
            <p>
              Files from this folder will merge with the workspace. Other computers will receive your local
              files too.
            </p>
          ) : (
            !selected.length && <p>This folder stays on this computer until you invite another one.</p>
          )}
          {!invite && sharingWith.some((d) => d.os === 'server') && (
            <Hint>
              After creating this workspace, open its details and choose Set up folder beside your server.
            </Hint>
          )}
          {!!sharingWith.length && (
            <Hint kind="warn">
              Elsewhere keeps both versions of conflicting files. Deletions sync too, so keep a separate
              backup.
            </Hint>
          )}
          <div className="dialog-actions">
            <button onClick={() => review(undefined)}>Back</button>
            <Submit action={action} done={() => go('workspaces')}>
              {invite ? 'Join workspace' : 'Create workspace'}
            </Submit>
          </div>
        </>
      )}
    </Dialog>
  )
}

function ServerDialog({ ws, peer }: { ws: Workspace; peer: string }) {
  const { open, refresh, toast } = useApp()
  const [info, setInfo] = useState<ServerFolder>()
  const [name, setName] = useState(ws.name)
  const [error, setError] = useState('')
  const [saving, setSaving] = useState(false)
  const [attempt, retry] = useState(0)
  const server = ws.members.find((m) => m.id === peer)
  useEffect(() => {
    let active = true
    setError('')
    void api
      .serverFolder(peer, ws.id)
      .then((value) => {
        if (active) setInfo(value)
      })
      .catch((e) => {
        if (active) setError(String(e))
      })
    return () => {
      active = false
    }
  }, [ws.id, peer, attempt])
  const create = async () => {
    setSaving(true)
    setError('')
    try {
      const result = await api.serverFolder(peer, ws.id, name.trim())
      setInfo(result)
      await refresh()
      toast('Server folder linked')
    } catch (e) {
      setError(String(e))
    } finally {
      setSaving(false)
    }
  }
  return (
    <Dialog title="Server folder">
      <section className="review">
        <strong>
          <Computer os="server" />
          {server?.name}
        </strong>
        {info && (
          <div>
            Elsewhere {info.version}
            {info.available !== null && ' · ' + size(info.available) + ' free'}
          </div>
        )}
        {info?.folder && <code>{info.folder}</code>}
      </section>
      {!info && !error && (
        <p>
          <Spinner /> Checking the server…
        </p>
      )}
      {info &&
        (info.folder ? (
          <p>
            This folder is linked to <strong>{ws.name}</strong>. Changes sync in both directions.
          </p>
        ) : (
          <>
            <Field label="New folder on the server">
              <input
                value={name}
                maxLength={255}
                disabled={saving}
                onChange={(e) => setName(e.target.value)}
              />
            </Field>
            <p>
              Use a single folder name. Files and deletions will sync both ways. To merge an existing folder,
              use the server terminal.
            </p>
          </>
        ))}
      {error && <Hint kind="error">{error}</Hint>}
      <div className="dialog-actions">
        <button disabled={saving} onClick={() => open(null)}>
          {info?.folder ? 'Done' : 'Cancel'}
        </button>
        {!info && error && (
          <button className="primary" onClick={() => retry(attempt + 1)}>
            Try again
          </button>
        )}
        {info && !info.folder && (
          <button className="primary" aria-busy={saving} disabled={saving || !name.trim()} onClick={create}>
            {saving ? <Spinner /> : <FolderClosed />}Create and sync
          </button>
        )}
      </div>
    </Dialog>
  )
}

function WorkspaceAction({ ws, type }: { ws: Workspace; type: Panel['type'] }) {
  const { open, data } = useApp()
  const { id } = ws
  const [text, write] = useState(ws.rules)
  const [original, remember] = useState(ws.rules)
  const [reviewToken, review] = useState(ws.deletions?.token)
  const [selected, select] = useState(ws.members.map((m) => m.id))
  const [peer, choose] = useState(ws.notifyPeer ?? ws.members[0]?.id ?? '')
  const cancel = <button onClick={() => open(null)}>Cancel</button>
  if (type === 'members')
    return (
      <Dialog title="Manage computers">
        <p>
          Each selected computer can join {ws.name} with one folder. Removing a computer leaves its existing
          files in place.
        </p>
        <Checklist selected={selected} select={select} />
        {!data.devices.some((d) => d.paired) && (
          <button onClick={() => open({ type: 'link' })}>
            <Link2 />
            Link a computer
          </button>
        )}
        <div className="dialog-actions">
          {cancel}
          <Submit action={{ type: 'setMembers', id, peers: selected }}>Save invitations</Submit>
        </div>
      </Dialog>
    )
  if (type === 'skipped')
    return (
      <Dialog title="Skipped items">
        <p>
          These entries stayed local during the last full scan of <b>{ws.name}</b>. A skipped folder counts as
          one item.
        </p>
        <SkippedList summary={ws} />
        <div className="dialog-actions">
          <button onClick={() => open(null)}>Close</button>
          <button
            className="primary"
            disabled={ws.paused || ws.revoked}
            onClick={() => open({ type: 'rules', id })}
          >
            <FileSliders />
            Ignore rules
          </button>
        </div>
      </Dialog>
    )
  if (type === 'rules')
    return (
      <Dialog title="Ignore rules">
        <p>
          <b>{ws.name}</b> shares this .ignore file. Write one Git-style pattern per line. Excluding files
          leaves existing copies in place.
        </p>
        <textarea
          data-initial-focus
          className="rules"
          aria-label="Ignore rules"
          rows={7}
          value={text}
          onChange={(e) => write(e.target.value)}
          placeholder={'node_modules/\ntarget/\n*.tmp\n!keep.tmp'}
          spellCheck={false}
        />
        <RuleTester text={text} />
        {original !== ws.rules ? (
          <Hint kind="warn">
            The .ignore file changed while you were editing.{' '}
            <button
              className="link"
              onClick={() => {
                remember(ws.rules)
                write(ws.rules)
              }}
            >
              Load latest rules
            </button>
          </Hint>
        ) : (
          <p className="micro">Other computers may ask for approval before sharing newly included files.</p>
        )}
        <div className="dialog-actions">
          {cancel}
          <Submit
            disabled={original !== ws.rules || text === ws.rules || ws.paused || ws.revoked}
            action={{ type: 'rules', id, text, original }}
          >
            Save rules
          </Submit>
        </div>
      </Dialog>
    )
  if (type === 'deleteReview' && ws.deletions)
    return (
      <Dialog title="Review deletions">
        <Hint kind="warn">
          {quantity(ws.deletions.count, 'item')} disappeared from {ws.name}. Approving sends these deletions
          to every member.
        </Hint>
        <pre>
          {ws.deletions.sample.join('\n')}
          {ws.deletions.count > ws.deletions.sample.length ? '\n…' : ''}
        </pre>
        {reviewToken !== ws.deletions.token ? (
          <Hint kind="warn">The list changed during review. Check the updated paths before approving.</Hint>
        ) : (
          <p>To stop the deletions, restore the local files and rescan the workspace.</p>
        )}
        <div className="dialog-actions">
          <button onClick={() => open(null)}>Keep on hold</button>
          {reviewToken !== ws.deletions.token ? (
            <button onClick={() => review(ws.deletions?.token)}>Review updated list</button>
          ) : (
            <Submit danger action={{ type: 'approveDeletions', id, token: ws.deletions.token }}>
              Approve deletions
            </Submit>
          )}
        </div>
      </Dialog>
    )
  if (type === 'ruleReview' && ws.review)
    return (
      <Dialog title="Review ignore rules">
        <Hint kind="warn">
          An incoming .ignore change could share previously excluded files. Check both copies.
        </Hint>
        <div>
          <div className="label">Your rules</div>
          <pre>{ws.rules || 'No exclusions'}</pre>
        </div>
        <div>
          <div className="label">
            From {ws.members.find((m) => m.id === ws.review?.peer)?.name ?? 'another computer'}
          </div>
          <pre>{ws.review.text || 'No exclusions'}</pre>
        </div>
        <div className="dialog-actions">
          <Submit action={{ type: 'resolveRules', id, accept: false }}>Keep mine</Submit>
          <Submit action={{ type: 'resolveRules', id, accept: true }}>Use incoming</Submit>
        </div>
      </Dialog>
    )
  if (type === 'destination')
    return (
      <Dialog title="Notify when ready">
        <p>
          Get one alert when the selected computer has confirmed the current contents of {ws.name}. This
          request lasts until Elsewhere quits.
        </p>
        <Field label="Destination">
          <select value={peer} onChange={(e) => choose(e.target.value)}>
            {ws.members.map((m) => (
              <option value={m.id} key={m.id}>
                {m.name}
              </option>
            ))}
          </select>
        </Field>
        {!data.settings.notifications && (
          <Hint>Desktop notifications are off. The confirmation will appear in Activity.</Hint>
        )}
        <div className="dialog-actions">
          {ws.notifyPeer ? <Submit action={{ type: 'watch', id, peer: null }}>Remove alert</Submit> : cancel}
          <Submit action={{ type: 'watch', id, peer }} disabled={!peer}>
            <Bell />
            Notify me
          </Submit>
        </div>
      </Dialog>
    )
  return (
    <Dialog title="Workspace updated">
      <p>This item has already been resolved.</p>
    </Dialog>
  )
}

export function Panels({
  panel,
  incoming,
  dismissLink,
}: {
  panel: Panel | null
  incoming: LinkRequest | null
  dismissLink: () => void
}) {
  const { data, open } = useApp()
  if (incoming)
    return (
      <Dialog title="Approve computer" close={dismissLink}>
        <Verify request={incoming} />
        <div className="dialog-actions">
          <Submit danger action={{ type: 'approve', id: incoming.id, accept: false }}>
            Decline
          </Submit>
          <Submit action={{ type: 'approve', id: incoming.id, accept: true }}>Approve link</Submit>
        </div>
      </Dialog>
    )
  if (!panel) return null
  if (panel.type === 'link' || panel.type === 'paste') return <LinkDialog paste={panel.type === 'paste'} />
  if (panel.type === 'create') return <WorkspaceDialog />
  if (panel.type === 'confirm')
    return (
      <Dialog title={panel.title}>
        <p>{panel.body}</p>
        <div className="dialog-actions">
          <button onClick={() => open(null)}>Cancel</button>
          <Submit danger action={panel.action}>
            {panel.button}
          </Submit>
        </div>
      </Dialog>
    )
  if (!('id' in panel)) return null
  if (panel.type === 'join') {
    const invite = data.invitations.find((i) => i.id === panel.id)
    return invite ? <WorkspaceDialog invite={invite} /> : null
  }
  const ws = data.workspaces.find((w) => w.id === panel.id)
  if (panel.type === 'server') return ws ? <ServerDialog key={panel.peer} ws={ws} peer={panel.peer} /> : null
  return ws ? <WorkspaceAction ws={ws} type={panel.type} /> : null
}
