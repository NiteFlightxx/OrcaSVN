import { toWorkspaceRelativePath } from './workspacePath'

// WC_NOT_UP_TO_DATE, FS_TXN_OUT_OF_DATE, FS_OUT_OF_DATE, RA_OUT_OF_DATE.
const staleError = /^\s*svn(?:\.exe)?:\s+E(?:155011|160028|160042|170004):\s*(.*)$/i
const quotedPath = /'(.+)'|"(.+)"|‘(.+)’|[“„](.+)”|「(.+)」/

export function describeCommitFailure(details: string, workspace: string) {
  const local = new Set<string>()
  const remote = new Set<string>()
  let outOfDate = false

  for (const line of details.split(/\r?\n/)) {
    const match = staleError.exec(line)
    if (!match) continue
    outOfDate = true
    const path = quotedPath.exec(match[1])?.slice(1).find(Boolean)
    if (!path) continue
    const relative = toWorkspaceRelativePath(path, workspace)
    if (relative) local.add(relative)
    else if (relative === null) remote.add(path.replace(/\\/g, '/'))
  }

  const localPaths = [...local]
  const remoteOnly = [...remote].filter((path) =>
    !localPaths.some((relative) => path.endsWith('/' + relative)),
  )
  return { outOfDate, paths: [...localPaths, ...remoteOnly] }
}
