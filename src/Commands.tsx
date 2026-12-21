import { useEffect, useRef, useState } from 'react'
import {
  Bell,
  Check,
  Clock3,
  Copy,
  Devices,
  Enter,
  FileSliders,
  FolderClosed,
  FolderOpen,
  FolderPlus,
  Gear,
  Grid,
  History,
  Keyboard,
  Link2,
  Paste,
  Pause,
  Play,
  Search,
  Server,
  Help,
  Sidebar,
  type Icon,
} from './icons'
import { Dialog, type Page, useApp } from './ui'

export const nav = [
  ['workspaces', 'Workspaces', Grid, '1'],
  ['computers', 'Computers', Devices, '2'],
  ['activity', 'Activity', Clock3, '3'],
  ['settings', 'Settings', Gear, ','],
] as const

export function Key({ children }: { children: string }) {
  const { data } = useApp()
  return (
    <span className="keys" aria-hidden>
      {children.split(' ').map((k) => (
        <kbd key={k}>{k === 'Ctrl' && data.device.os === 'macos' ? '⌘' : k}</kbd>
      ))}
    </span>
  )
}

type Choice = {
  name: string
  group: string
  Icon: Icon
  run: () => void
  key?: string
  extra?: string
  workspace?: string
}
export function CommandMenu({ collapse }: { collapse: () => void }) {
  const { open, go, act, data, selected } = useApp()
  const [query, filter] = useState('')
  const [index, point] = useState(0)
  const input = useRef<HTMLInputElement>(null)
  const buttons = useRef<Array<HTMLButtonElement | null>>([])
  const searching = !!query.trim()
  const workspaceCommands = data.workspaces
    .filter((w) => searching || w.id === selected)
    .flatMap((w): Choice[] => {
      const group = w.name
      const id = w.id
      const items: Choice[] = [
        {
          name: 'Open folder',
          group,
          Icon: FolderOpen,
          run: () => void act({ type: 'folder', id, recovery: false }),
        },
        {
          name: 'Copy folder path',
          group,
          Icon: Copy,
          run: () => void act({ type: 'copyPath', id }, 'Folder path copied'),
        },
        { name: 'View activity', group, Icon: Clock3, run: () => go('activity', id) },
        {
          name: 'Open recovery folder',
          group,
          Icon: History,
          run: () => void act({ type: 'folder', id, recovery: true }),
        },
      ]
      if (!w.revoked) {
        items.splice(1, 0, {
          name: w.paused ? 'Resume syncing' : 'Pause syncing',
          group,
          Icon: w.paused ? Play : Pause,
          run: () => void act({ type: 'pause', id, paused: !w.paused }),
        })
        if (!w.paused) {
          items.push({
            name: 'Ignore rules',
            group,
            Icon: FileSliders,
            run: () => open({ type: 'rules', id }),
          })
          if (w.members.length)
            items.push({
              name: 'Notify when ready',
              group,
              Icon: Bell,
              run: () => open({ type: 'destination', id }),
            })
        }
      }
      return items.map((item) => ({ ...item, workspace: id }))
    })
  const choices: Choice[] = [
    ...(!searching ? workspaceCommands : []),
    {
      name: 'New workspace',
      key: 'Ctrl N',
      group: 'Actions',
      Icon: FolderPlus,
      run: () => open({ type: 'create' }),
    },
    {
      name: 'Link a computer',
      key: 'Ctrl L',
      group: 'Actions',
      Icon: Link2,
      run: () => open({ type: 'link' }),
    },
    { name: 'Enter a code', group: 'Actions', Icon: Paste, run: () => open({ type: 'paste' }) },
    {
      name: 'Link a server',
      group: 'Actions',
      Icon: Server,
      extra: 'VPS Ubuntu Dokploy',
      run: () => open({ type: 'linkServer' }),
    },
    {
      name: 'How to sync',
      group: 'Help',
      Icon: Help,
      extra: 'setup guide invitation',
      run: () => open({ type: 'guide' }),
    },
    ...data.workspaces.map((w) => ({
      name: w.name,
      extra: w.path,
      group: 'Workspaces',
      Icon: FolderClosed,
      run: () => go('workspaces', w.id),
    })),
    ...nav.map(([id, name, Icon, k]) => ({
      name: 'Go to ' + name,
      key: 'Ctrl ' + k,
      group: 'Navigation',
      Icon,
      run: () => go(id as Page),
    })),
    { name: 'Toggle sidebar', key: 'Ctrl \\', group: 'Navigation', Icon: Sidebar, run: collapse },
    {
      name: 'Keyboard shortcuts',
      key: '?',
      group: 'Navigation',
      Icon: Keyboard,
      run: () => open({ type: 'shortcuts' }),
    },
    ...(searching ? workspaceCommands : []),
  ]
  const terms = query.trim().toLowerCase().split(/\s+/)
  const items = choices.filter((c) => {
    const search = (c.name + ' ' + c.group + ' ' + (c.extra ?? '')).toLowerCase()
    return terms.every((term) => search.includes(term))
  })
  const active = Math.max(0, Math.min(index, items.length - 1))
  const run = (c: Choice) => {
    open(null)
    c.run()
  }
  useEffect(() => {
    input.current?.focus()
  }, [])
  useEffect(() => {
    if (active === 0) document.getElementById('commands')?.scrollTo(0, 0)
    else buttons.current[active]?.scrollIntoView({ block: 'nearest' })
  }, [active, query])
  return (
    <Dialog title="Command menu" wide>
      <div className="search-box">
        <Search />
        <input
          ref={input}
          role="combobox"
          aria-controls="commands"
          aria-expanded
          aria-activedescendant={items.length ? 'command-' + active : undefined}
          aria-label="Search commands and folders"
          placeholder="Search workspaces and actions…"
          value={query}
          onChange={(e) => {
            filter(e.target.value)
            point(0)
          }}
          onKeyDown={(e) => {
            if (!items.length) return
            if (e.key === 'Enter') {
              e.preventDefault()
              run(items[active])
            }
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
              e.preventDefault()
              point((active + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length)
            }
          }}
        />
        <button onClick={() => open(null)}>Esc</button>
      </div>
      <div id="commands" role="listbox" aria-label="Actions">
        {!items.length && <div className="no-results">No actions match “{query}”</div>}
        {items.map((c, i) => (
          <div key={c.group + c.name + i}>
            {(c.group !== items[i - 1]?.group || c.workspace !== items[i - 1]?.workspace) && (
              <div className="menu-group">{c.group}</div>
            )}
            <button
              type="button"
              tabIndex={-1}
              ref={(el) => {
                buttons.current[i] = el
              }}
              role="option"
              id={'command-' + i}
              aria-selected={active === i}
              aria-label={c.workspace ? c.name + ' · ' + c.group : c.name}
              onMouseMove={() => point(i)}
              onClick={() => run(c)}
            >
              <c.Icon />
              <span>{c.name}</span>
              {c.extra && <code>{c.extra}</code>}
              {c.key && <Key>{c.key}</Key>}
            </button>
          </div>
        ))}
      </div>
      <div className="menu-foot">
        <span>
          <Key>↑ ↓</Key> Navigate
        </span>
        <span>
          <Enter /> Run command
        </span>
      </div>
    </Dialog>
  )
}

export function Shortcuts() {
  const { open } = useApp()
  return (
    <Dialog title="Keyboard shortcuts">
      <div className="keyboard-list">
        {[
          ['Command menu', 'Ctrl K'],
          ['New workspace', 'Ctrl N'],
          ['Link a computer', 'Ctrl L'],
          ...nav.map(([, page, , key]) => [page, 'Ctrl ' + key]),
          ['Toggle sidebar', 'Ctrl \\'],
          ['Go back', 'Alt ←'],
          ['Go forward', 'Alt →'],
          ['Save settings', 'Ctrl S'],
          ['Save ignore rules', 'Ctrl Enter'],
          ['Keyboard shortcuts', '?'],
        ].map(([name, key]) => (
          <div key={name}>
            {name}
            <Key>{key}</Key>
          </div>
        ))}
      </div>
      <div className="dialog-actions">
        <button className="primary" onClick={() => open(null)}>
          <Check />
          Done
        </button>
      </div>
    </Dialog>
  )
}
