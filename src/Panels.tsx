import { useEffect, useRef, useState, type ReactNode } from 'react'
import {
  Bell,
  Check,
  ChevronRight,
  Copy,
  FolderOpen,
  Link2,
  RefreshCw,
  Server,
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
  pendingLabel,
  onPending,
}: {
  action: Action
  children: ReactNode
  disabled?: boolean
  danger?: boolean
  done?: (id: string | null) => void
  pendingLabel?: string
  onPending?: (pending: boolean) => void
}) {
  const [pending, busy] = useState(false)
  const [error, fail] = useState('')
  const { refresh, open } = useApp()
  async function run() {
    busy(true)
    onPending?.(true)
    fail('')
    try {
      const id = await api.action(action)
      await refresh()
      if (done) done(id)
      else open(null)
    } catch (e) {
      fail(String(e))
    } finally {
      busy(false)
      onPending?.(false)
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
        {pending && pendingLabel ? pendingLabel : children}
      </button>
    </>
  )
}

function Guide() {
  const { data, open, go } = useApp()
  const paired = data.devices.some((d) => d.paired)
  return (
    <Dialog title="How to sync a folder">
      <ol className="guide">
        <li>
          <strong>Link your devices once</strong>
          <p>
            In Computers, share a code with your other computer or choose Link a server. Compare the codes
            before approving. Linking alone shares no files.
          </p>
        </li>
        <li>
          <strong>Choose what to share</strong>
          <p>In Workspaces, click New workspace. Pick a folder here and select the devices to invite.</p>
        </li>
        <li>
          <strong>Choose the matching folder</strong>
          <p>
            For a server, click Set up folder here. For another computer, open Workspaces on that computer and
            click Choose folder.
          </p>
        </li>
      </ol>
      <Hint>Edits and deletions sync both ways. Keep a separate backup.</Hint>
      <details>
        <summary>Devices on different networks?</summary>
        <p>
          For two computers without a shared VPN, enable Internet discovery and relays in Settings, then
          restart both apps. For a public VPS, check that its UDP port (normally 43127) is reachable.
        </p>
      </details>
      <div className="dialog-actions">
        <button onClick={() => open(null)}>Close</button>
        <button className="primary" onClick={() => (paired ? go('workspaces') : go('computers'))}>
          {paired ? 'Open Workspaces' : 'Open Computers'}
          <ChevronRight />
        </button>
      </div>
    </Dialog>
  )
}

function TerminalCommand({ command }: { command: string }) {
  const [copied, setCopied] = useState('')
  const [manual, setManual] = useState(false)
  const copy = async () => {
    try {
      await api.copy(command)
      setCopied(command)
      setManual(false)
    } catch {
      setManual(true)
    }
  }
  return (
    <>
      <div className="terminal-command">
        <code>{command}</code>
        <button className="text" onClick={copy} aria-label={'Copy ' + command}>
          {copied === command ? <Check /> : <Copy />}
          {copied === command ? 'Copied' : 'Copy'}
        </button>
      </div>
      {manual && <p>Select the command and copy it manually.</p>}
    </>
  )
}

function LinkDialog({ paste = false, server = false }: { paste?: boolean; server?: boolean }) {
  const { data, open, refresh, toast } = useApp()
  const [tab, choose] = useState<'send' | 'join' | 'server'>(server ? 'server' : paste ? 'join' : 'send')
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
      await api.link(code.replace(/\s/g, ''))
      await refresh()
      open(null)
      toast('Computer linked')
    } catch (e) {
      if (canceled.current) {
        open(null)
        toast('Link request canceled')
      } else {
        const message = String(e)
        if (/expired|timed out|declined/.test(message)) {
          write('')
          fail(
            message +
              (tab === 'server'
                ? ' Run elsewhere link on the server and paste the new code.'
                : ' Ask the other device for a new code and try again.'),
          )
        } else fail(message)
      }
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
    <Dialog title={tab === 'server' ? 'Link a server' : 'Link a computer'} close={close}>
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
        <button
          aria-pressed={tab === 'server'}
          disabled={pending}
          onClick={() => {
            if (invite) {
              issued(undefined)
              void api.action({ type: 'cancelInvite' }).catch((e) => fail(String(e)))
            }
            choose('server')
            fail('')
          }}
        >
          <Server />
          Server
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
          {tab === 'server' ? (
            <ol className="guide">
              <li>
                <strong>Open the server terminal</strong>
                <p>
                  In Dokploy, open Elsewhere Server, select Terminal and choose /bin/sh. Run this command.
                </p>
                <TerminalCommand command="elsewhere link" />
              </li>
              <li>
                <strong>Paste the private code here</strong>
                <p>Click Request link within 5 minutes. Keep the terminal open to approve the request.</p>
              </li>
            </ol>
          ) : (
            <p>
              On the other computer, click Link a computer, then Copy code. Paste the code here and request a
              link.
            </p>
          )}
          <textarea
            data-initial-focus
            autoFocus
            aria-label="Link code"
            className="code"
            rows={4}
            placeholder="elsewhere1.…"
            value={code}
            onChange={(e) => {
              write(e.target.value)
              fail('')
            }}
            spellCheck={false}
          />
        </>
      )}
      {tab === 'server' && !data.outgoing && (
        <p className="micro">
          Different networks are fine. Your server needs a reachable UDP port, usually 43127.
        </p>
      )}
      {tab !== 'server' && !data.relaysActive && !data.outgoing && (
        <p className="micro">
          Different networks? Unless you share a VPN, enable Internet discovery and relays in Settings and
          restart both computers’ apps first.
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
      {waiting && request.os === 'server' ? (
        <>
          <p>In the server terminal, run this command to see the request.</p>
          <TerminalCommand command="elsewhere status" />
          <p>Check the computer name and compare these characters with the terminal.</p>
          <div className="proof">{request.check}</div>
          <p>
            Only if they match, run this command on the server within 2 minutes. Otherwise cancel the request.
          </p>
          <TerminalCommand command={'elsewhere approve ' + request.check} />
        </>
      ) : (
        <>
          <p>
            Check that this code matches on both computers.{' '}
            {waiting ? 'Confirm on the other computer.' : 'Only approve a computer you recognize.'}
          </p>
          <div className="proof">{request.check}</div>
        </>
      )}
    </>
  )
}

function Checklist({ selected, select }: { selected: string[]; select: (value: string[]) => void }) {
  const { data } = useApp()
  const devices = data.devices.filter((d) => d.paired)
  return (
    <div>
      <div className="label">Choose devices to share with</div>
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
          <span>
            {item.source && <bdi>{item.source}</bdi>}
            {item.reason}
          </span>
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

function RuleTester({ id, text }: { id: string; text: string }) {
  const [path, setPath] = useState('')
  const [result, update] = useState<RuleMatch | string | null>(null)
  useEffect(() => {
    update(null)
    if (!path) return
    let active = true
    const timer = window.setTimeout(() => {
      void api
        .testRules(id, text, path)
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
  }, [id, text, path])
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
                {' by '}
                <bdi>{result.source}</bdi>
                {result.line ? ' line ' + result.line : ''} · <code>{result.pattern}</code>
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

function ShareFolder({ peer }: { peer: string }) {
  const { open, go, data } = useApp()
  const device = data.devices.find((d) => d.id === peer)
  const [selected, select] = useState('')
  const choices = data.workspaces.filter(
    (w) => w.owner === data.device.id && !w.revoked && !w.members.some((m) => m.id === peer),
  )
  const ws = choices.find((w) => w.id === selected)
  if (!device?.paired)
    return (
      <Dialog title="Computer unlinked">
        <p>Link this computer again to share a folder.</p>
      </Dialog>
    )
  if (!choices.length && !selected) return <WorkspaceDialog peer={peer} />
  return (
    <Dialog title={'Share with ' + device.name}>
      <p>Choose a workspace you own or start with another folder.</p>
      <div className="checks">
        {choices.map((w) => (
          <label key={w.id} className="check">
            <input type="radio" name="space" checked={selected === w.id} onChange={() => select(w.id)} />
            <span className="grow">
              <strong>{w.name}</strong>
              <small title={w.path}>{w.path}</small>
            </span>
          </label>
        ))}
      </div>
      <button onClick={() => open({ type: 'createFor', peer })}>
        <FolderOpen />
        Use a different folder
      </button>
      {ws && (
        <Hint>
          {device.os === 'server'
            ? 'After inviting the server, click Set up folder to accept.'
            : 'After inviting this computer, open Workspaces there and click Choose folder.'}{' '}
          Files and deletions sync both ways.
        </Hint>
      )}
      <div className="dialog-actions">
        <button onClick={() => open(null)}>Cancel</button>
        {ws && (
          <Submit
            action={{ type: 'setMembers', id: ws.id, peers: [...ws.members.map((m) => m.id), peer] }}
            done={() => go('workspaces', ws.id)}
          >
            Invite {device.name}
          </Submit>
        )}
      </div>
    </Dialog>
  )
}

function WorkspaceDialog({ invite, peer }: { invite?: Offer; peer?: string }) {
  const { go, open, data, toast } = useApp()
  const [name, rename] = useState(invite?.name ?? '')
  const [path, choose] = useState('')
  const [selected, select] = useState<string[]>(peer ? [peer] : [])
  const [preview, review] = useState<Preview>()
  const [saving, setSaving] = useState(false)
  const [checked, setChecked] = useState<number | null>(null)
  const scan = useRef<ReturnType<typeof api.preview> | null>(null)
  const pending = checked !== null
  const [error, fail] = useState('')
  useEffect(
    () => () => {
      const current = scan.current
      scan.current = null
      void current?.stop().catch(() => {})
    },
    [],
  )
  const stop = () => {
    const current = scan.current
    if (!current) return
    scan.current = null
    setChecked(null)
    void current.stop().catch((e) => fail(String(e)))
  }
  const browse = async () => {
    try {
      const result = await api.choose()
      if (result) {
        choose(result)
        fail('')
      }
    } catch (e) {
      fail(String(e))
    }
  }
  const inspect = async () => {
    if (scan.current) return
    fail('')
    setChecked(0)
    const current = api.preview(path.trim(), (count) => {
      if (scan.current === current) setChecked(count)
    })
    scan.current = current
    try {
      const result = await current.result
      if (scan.current === current) review(result)
    } catch (e) {
      if (scan.current === current) fail(String(e))
    } finally {
      if (scan.current === current) {
        scan.current = null
        setChecked(null)
      }
    }
  }
  const reviewedPath = preview?.path ?? path.trim()
  const folderName = path.trim().split(/[\\/]/).filter(Boolean).pop()?.slice(0, 64) ?? ''
  const workspaceName = name.trim() || folderName
  const action: Action = invite
    ? { type: 'join', id: invite.id, path: reviewedPath }
    : { type: 'create', name: workspaceName, path: reviewedPath, peers: selected }
  const sharingWith = invite?.members ?? data.devices.filter((d) => selected.includes(d.id))
  return (
    <Dialog
      title={
        pending
          ? 'Checking folder'
          : preview
            ? 'Review workspace'
            : invite
              ? 'Join ' + invite.name
              : 'New workspace'
      }
      dismissOutside={false}
      close={pending ? stop : undefined}
    >
      {pending ? (
        <>
          <section className="review">
            <strong>
              <FolderClosed weight="duotone" />
              {workspaceName}
            </strong>
            <code>{path.trim()}</code>
          </section>
          <div className="scan-progress">
            <Spinner />
            <strong>
              {checked ? quantity(checked, 'item') + ' checked' : 'Reading folder and ignore rules…'}
            </strong>
          </div>
          <p role="status">
            Large folders can take a few minutes. Nothing is shared until you review the results and click{' '}
            <b>{invite ? 'Join workspace' : 'Create workspace'}</b>.
          </p>
          <div className="dialog-actions">
            <span className="micro grow">Stopping keeps your choices.</span>
            <button onClick={stop}>Stop checking</button>
          </div>
        </>
      ) : !preview ? (
        <>
          <div>
            <label className="label" htmlFor="local-path">
              Folder on this computer
            </label>
            <div className="path-field">
              <input
                id="local-path"
                data-initial-focus
                placeholder="Enter a local folder path"
                value={path}
                onChange={(e) => choose(e.target.value)}
                spellCheck={false}
              />
              <button onClick={browse}>
                <FolderOpen />
                Browse
              </button>
            </div>
            <p className="micro">
              {invite
                ? 'Choose an empty folder to download a copy, or an existing one to combine files.'
                : 'Review before sharing. Elsewhere automatically follows .gitignore files in this folder and its subfolders.'}
            </p>
          </div>
          {!invite && (
            <Field label="Workspace name">
              <input
                value={name}
                onChange={(e) => rename(e.target.value)}
                maxLength={64}
                placeholder={folderName || 'Uses the folder name by default'}
              />
            </Field>
          )}
          {invite ? (
            <Hint>
              Share with {invite.members.map((d) => d.name).join(', ')}. Each computer uses its own folder.
            </Hint>
          ) : (
            <Checklist selected={selected} select={select} />
          )}
          {error && <Hint kind="error">{error}</Hint>}
          <div className="dialog-actions">
            <button onClick={() => open(null)}>Cancel</button>
            <button className="primary" onClick={inspect} disabled={!workspaceName || !path.trim()}>
              Review folder <ChevronRight />
            </button>
          </div>
        </>
      ) : (
        <>
          <section className="review">
            <strong>
              <FolderClosed weight="duotone" />
              {workspaceName}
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
            <Hint>Next, click Set up folder to create the matching folder on your server.</Hint>
          )}
          {!invite && sharingWith.some((d) => d.os !== 'server') && (
            <p>To accept, open Workspaces on each invited computer and click Choose folder.</p>
          )}
          {!!sharingWith.length && (
            <p className="micro">
              Devices in this workspace can see your folder name. Its parent path stays private.
            </p>
          )}
          {!!sharingWith.length && (
            <Hint kind="warn">
              Elsewhere keeps both versions of conflicting files. Deletions sync too, so keep a separate
              backup.
            </Hint>
          )}
          <div className="dialog-actions">
            <button disabled={saving} onClick={() => review(undefined)}>
              Back
            </button>
            <Submit
              action={action}
              onPending={setSaving}
              pendingLabel={invite ? 'Joining workspace…' : 'Creating workspace…'}
              done={(id) => {
                go('workspaces', id ?? undefined)
                toast(invite ? 'Joined ' + workspaceName : 'Created ' + workspaceName)
              }}
            >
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
  const invalidName = /^\.|[\\/:<>"|?*]|\.$/.test(name.trim())
  useEffect(() => {
    let active = true
    let timer: number | undefined
    setError('')
    async function check(remaining: number) {
      try {
        const value = await api.serverFolder(peer, ws.id)
        if (active) setInfo(value)
      } catch (e) {
        if (!active) return
        if (remaining && String(e).includes('has not received this invitation')) {
          timer = window.setTimeout(() => void check(remaining - 1), 1200)
        } else setError(String(e))
      }
    }
    void check(3)
    return () => {
      active = false
      window.clearTimeout(timer)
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
    <Dialog title={info?.folder ? 'Server folder linked' : 'Set up server folder'} dismissOutside={false}>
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
        <div>On this computer</div>
        <code>{ws.path}</code>
        {info?.folder && (
          <div>
            On {server?.name}
            <code>{server?.folder || info.folder}</code>
          </div>
        )}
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
            <p>
              Accept the invitation to <b>{ws.name}</b> by creating a new folder on <b>{server?.name}</b>. No
              terminal needed.
            </p>
            <Field label="New folder on the server">
              <input
                value={name}
                maxLength={255}
                disabled={saving}
                onChange={(e) => {
                  setName(e.target.value)
                  setError('')
                }}
              />
            </Field>
            {invalidName && (
              <Hint kind="error">
                Enter a folder name like Studio, without a path, special characters or a dot at either end.
              </Hint>
            )}
            <Hint>Files and deletions will sync both ways. Existing server folders stay separate.</Hint>
            <details>
              <summary>Use an existing server folder</summary>
              <p>
                Back up both folders first. In the server terminal, replace FOLDER with the name of a folder
                under the sync root. This merges its files with this computer.
              </p>
              <code className="merge-command">elsewhere join {ws.id} "FOLDER" --merge</code>
            </details>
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
          <button
            className="primary"
            aria-busy={saving}
            disabled={saving || !name.trim() || invalidName}
            onClick={create}
          >
            {saving ? (
              <>
                <Spinner />
                Creating folder…
              </>
            ) : (
              <>
                <FolderClosed />
                Create and sync
              </>
            )}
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
          <b>{ws.name}</b> already follows .gitignore files in each folder. Add extra exclusions to the shared
          .ignore below, one pattern per line. Existing copies stay in place.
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
        <RuleTester id={ws.id} text={text} />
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
  if (panel.type === 'guide') return <Guide />
  if (panel.type === 'linkServer') return <LinkDialog server />
  if (panel.type === 'link' || panel.type === 'paste') return <LinkDialog paste={panel.type === 'paste'} />
  if (panel.type === 'share') return <ShareFolder peer={panel.peer} />
  if (panel.type === 'createFor') return <WorkspaceDialog peer={panel.peer} />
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
