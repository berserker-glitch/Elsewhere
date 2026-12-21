import { type Workspace, type Device, type Member, platform } from './api'
import { Computer, Status, useApp } from './ui'
import { ChevronRight, Copy, FolderOpen } from './icons'

function RemoteFolder({ ws, member }: { ws: Workspace; member: Member }) {
  const { data, open } = useApp()
  const server = member.os === 'server'
  const owner = data.device.id === ws.owner
  const manage = () => open({ type: 'server', id: ws.id, peer: member.id })
  if (member.state === 'invited') {
    if (server && owner)
      return (
        <>
          <td className="pending-folder">Create a folder on {member.name} to start syncing.</td>
          <td>
            <button className="primary" onClick={manage}>
              Set up folder
              <ChevronRight />
            </button>
          </td>
        </>
      )
    return (
      <>
        <td className="pending-folder">
          {server ? (
            'Ask the workspace owner to set up the server folder.'
          ) : (
            <>
              On <b>{member.name}</b>, open Workspaces and click <b>Choose folder</b> for {ws.name}.
            </>
          )}
        </td>
        <td>
          <Status value="invited" />
        </td>
      </>
    )
  }
  const folder = member.folder
  const online = data.devices.find((d) => d.id === member.id)?.online
  const unknown = ws.revoked
    ? 'No longer shared'
    : !online
      ? 'Reconnect to see folder'
      : member.state === 'paused'
        ? 'Resume to see folder'
        : member.state === 'checking'
          ? 'Checking folder…'
          : 'Update the other device to see its folder'
  return (
    <>
      <td>
        {server && owner && online && !ws.revoked ? (
          <button className="text server-location" onClick={manage} title="View server folder details">
            <bdi>{folder || 'View server folder'}</bdi>
            <ChevronRight />
          </button>
        ) : folder ? (
          <bdi>{folder}</bdi>
        ) : (
          <span className="muted-folder">{unknown}</span>
        )}
        {folder && !online && <small>Last known folder</small>}
      </td>
      <td>
        <Status value={member.state} />
      </td>
    </>
  )
}

export function DeviceShares({ device, spaces }: { device: Device; spaces: Workspace[] }) {
  const { go } = useApp()
  return (
    <table className="folder-map device-shares" aria-label={'Folders shared with ' + device.name}>
      <thead>
        <tr>
          <th>Workspace</th>
          <th>On this computer</th>
          <th>On {device.name}</th>
          <th>Sync</th>
        </tr>
      </thead>
      <tbody>
        {spaces.map((ws) => {
          const member = ws.members.find((m) => m.id === device.id)
          return (
            member && (
              <tr key={ws.id}>
                <th scope="row">
                  <button className="text workspace-link" onClick={() => go('workspaces', ws.id)}>
                    <span>{ws.name}</span>
                    <ChevronRight />
                  </button>
                </th>
                <td title={ws.path}>
                  <bdi>{ws.path.split(/[\\/]/).filter(Boolean).pop() || ws.path}</bdi>
                  <small className="short-path">
                    <bdi>{ws.path}</bdi>
                  </small>
                </td>
                <RemoteFolder member={member} ws={ws} />
              </tr>
            )
          )
        })}
      </tbody>
    </table>
  )
}

export function FolderMap({ ws }: { ws: Workspace }) {
  const { data, act } = useApp()
  const local = data.device
  return (
    <table className="folder-map" aria-label={'Folders in ' + ws.name}>
      <thead>
        <tr>
          <th>Computer</th>
          <th>Folder</th>
          <th>Status &amp; actions</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <th scope="row">
            <div className="machine">
              <Computer os={local.os} size={18} />
              <span>
                This computer<small>{local.name}</small>
              </span>
            </div>
          </th>
          <td>
            <bdi>{ws.path}</bdi>
          </td>
          <td>
            <div className="location-actions">
              <button
                className="icon"
                title="Copy folder path"
                aria-label="Copy folder path"
                onClick={() => act({ type: 'copyPath', id: ws.id }, 'Folder path copied')}
              >
                <Copy />
              </button>
              <button
                className="text"
                title={ws.path}
                onClick={() => act({ type: 'folder', id: ws.id, recovery: false })}
              >
                <FolderOpen />
                Open folder
              </button>
            </div>
          </td>
        </tr>
        {ws.members.map((m) => (
          <tr key={m.id}>
            <th scope="row">
              <div className="machine">
                <Computer os={m.os} size={18} />
                <span>
                  {m.name}
                  <small>{platform(m.os)}</small>
                </span>
              </div>
            </th>
            <RemoteFolder member={m} ws={ws} />
          </tr>
        ))}
      </tbody>
    </table>
  )
}
