export interface CommandResult {
  success: boolean
  output: string
  error: string | null
  conflicts?: string[]
  remaining_deleted_paths?: string[]
}

export interface SvnStatus {
  path: string
  status: string
  status_code: string
  prop_status: string
  locked: boolean
  history: boolean
  switched: boolean
}

export interface SvnLogEntry {
  revision: number
  author: string
  date: string
  message: string
  changed_paths: SvnLogPath[]
}

export interface SvnLogPath {
  path: string
  action: string
}

export interface RevisionPresence {
  revision: number
  state: 'included' | 'pending' | 'partial' | 'unknown'
  included: number
  pending: number
  unknown: number
  reasons?: string[]
  basis?: 'range' | 'paths'
}
export interface HistoryPresence {
  workingUrl: string
  baseRevision: number
  scopeMatches: boolean
  baseFingerprint?: string | null
  rows: RevisionPresence[]
}

export interface SvnInfo {
  path: string
  url: string
  repository_root: string
  revision: number
  node_kind: string
  schedule: string
}

export interface SvnAuthUser {
  username: string
  realm: string
}

export interface DiffResult {
  path: string
  diff: string
  old_revision: number
  new_revision: number
}

export interface BlameLine {
  revision: number
  author: string
  line: string
}

export interface StashHunk {
  id: string
  header: string
  lines: string[]
  added: number
  removed: number
}

export interface StashFile {
  path: string
  header: string[]
  hunks: StashHunk[]
}

export interface StashEntry {
  id: string
  name: string
  workspacePath: string
  createdAt: string
  patch: string
  files: string[]
  hunkCount: number
  unversionedFiles?: StashUnversionedEntry[]
}

export interface StashUnversionedEntry {
  path: string
  kind: 'file' | 'directory'
  contentBase64?: string
}
