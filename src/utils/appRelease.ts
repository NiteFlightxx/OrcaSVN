import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-shell'
import packageInfo from '../../package.json'

export const appVersion = packageInfo.version

export function openReleasePage() {
  return open('https://github.com/NiteFlightxx/OrcaSVN/releases')
}

export async function downloadUpdate() {
  const installer = await invoke<string | null>('latest_windows_installer')
  if (!installer) return false
  await open(installer)
  return true
}
