import { createContext, useContext, useEffect, useRef, type ReactNode } from 'react'
import { CheckCircle, CircleAlert, Cpu, Laptop, LoaderCircle, Monitor, Pause, Server, X } from './icons'
import { type Action, type Snapshot } from './api'

export type Page = 'workspaces' | 'computers' | 'activity' | 'settings'
export type Panel =
  | { type: 'server'; id: string; peer: string }
  | { type: 'share' | 'createFor'; peer: string }
  | { type: 'link' | 'create' | 'paste' | 'commands' | 'shortcuts' | 'guide' | 'linkServer' }
  | {
      type: 'join' | 'members' | 'rules' | 'skipped' | 'deleteReview' | 'ruleReview' | 'destination'
      id: string
    }
  | { type: 'confirm'; title: string; body: string; button: string; action: Action }

interface AppContext {
  data: Snapshot
  page: Page
  selected: string | null
  go: (page: Page, workspace?: string) => void
  open: (panel: Panel | null) => void
  toast: (message: string, error?: boolean) => void
  act: (action: Action, message?: string) => Promise<boolean>
  refresh: () => Promise<void>
}
export const Context = createContext<AppContext | null>(null)
export function useApp() {
  return useContext(Context)!
}

export function Computer({ os, size = 21 }: { os: string; size?: number }) {
  const Icon = os === 'server' ? Server : os === 'macos' ? Laptop : os === 'linux' ? Cpu : Monitor
  return <Icon size={size} aria-hidden />
}
export function Spinner() {
  return <LoaderCircle size={17} className="spin" aria-label="Working" />
}

const names: Record<string, string> = {
  synced: 'Up to date',
  syncing: 'Syncing',
  paused: 'Paused',
  review: 'Review needed',
  attention: 'Needs attention',
  removed: 'Access removed',
  local: 'This computer only',
  indexing: 'Indexing',
  invited: 'Folder needed',
  checking: 'Checking',
  waiting: 'Waiting for computers',
  online: 'Connected',
  offline: 'Offline',
}
export const statusName = (value: string) => names[value] ?? value
export function Status({ value }: { value: string }) {
  return (
    <span className={'status ' + value}>
      {value === 'synced' ? (
        <CheckCircle size={15} weight="fill" />
      ) : ['indexing', 'checking', 'syncing'].includes(value) ? (
        <Spinner />
      ) : ['attention', 'review', 'removed'].includes(value) ? (
        <CircleAlert size={14} />
      ) : value === 'paused' ? (
        <Pause size={13} weight="fill" />
      ) : (
        <i />
      )}
      {statusName(value)}
    </span>
  )
}
export function Dialog({
  title,
  children,
  close,
  wide = false,
  dismissOutside = true,
}: {
  title: string
  children: ReactNode
  close?: () => void
  wide?: boolean
  dismissOutside?: boolean
}) {
  const { open } = useApp()
  const ref = useRef<HTMLDialogElement>(null)
  const dismiss = () => {
    if (ref.current?.querySelector('button[aria-busy="true"]')) return
    if (close) close()
    else open(null)
  }
  useEffect(() => {
    const el = ref.current!
    el.showModal()
    el.querySelector<HTMLElement>('[data-initial-focus]')?.focus()
    return () => el.close()
  }, [])
  return (
    <dialog
      ref={ref}
      className={wide ? 'wide' : ''}
      aria-labelledby="dialog-title"
      onKeyDown={(e) => {
        if (wide || e.defaultPrevented || e.nativeEvent.isComposing || e.key !== 'Enter') return
        const target = e.target as HTMLElement
        if (
          !target.matches('input:not([type=checkbox])') &&
          !(target.matches('textarea') && (e.ctrlKey || e.metaKey))
        )
          return
        const primary = e.currentTarget.querySelector<HTMLButtonElement>(
          '.dialog-actions button.primary:enabled',
        )
        if (primary) {
          e.preventDefault()
          primary.click()
        }
      }}
      onCancel={(e) => {
        e.preventDefault()
        dismiss()
      }}
      onMouseDown={(e) => {
        if (dismissOutside && e.target === ref.current) {
          const r = ref.current!.getBoundingClientRect()
          if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom)
            dismiss()
        }
      }}
    >
      <div className="dialog-title">
        <h2 id="dialog-title">{title}</h2>
        <button className="icon" aria-label="Close" onClick={dismiss}>
          <X />
        </button>
      </div>
      {children}
    </dialog>
  )
}
export function Hint({ children, kind = 'info' }: { children: ReactNode; kind?: 'info' | 'warn' | 'error' }) {
  return (
    <div className={'hint ' + kind} role={kind === 'error' ? 'alert' : undefined}>
      <CircleAlert size={17} />
      <div>{children}</div>
    </div>
  )
}
export function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
    </label>
  )
}
