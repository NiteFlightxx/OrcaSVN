import { useSettings } from './useSettings'
import { useWorkspaceStore } from '@/stores/workspace'
import { useWorkflowStore } from '@/stores/workflows'
import { invoke } from '@tauri-apps/api/core'
import { useI18n } from 'vue-i18n'
export function useExternalMerge() {
  const { settings } = useSettings(),
    workspace = useWorkspaceStore(),
    flow = useWorkflowStore(),
    { t } = useI18n()
  return {
    async open(file: string) {
      const executable = settings.mergeToolPath
      if (!executable.trim()) throw new Error(t('experience.toolMissing'))
      let args: unknown
      try {
        args = JSON.parse(settings.mergeToolArgs)
      } catch {
        throw new Error(t('experience.invalidArgs'))
      }
      if (!Array.isArray(args) || args.some((arg) => typeof arg !== 'string'))
        throw new Error(t('experience.invalidArgs'))
      const path = workspace.currentPath,
        expectedUrl = flow.identity?.url || workspace.svnInfo?.url
      if (!path || !expectedUrl) return
      await flow.perform(
        t('experience.externalMerge'),
        () =>
          invoke('workspace_external_merge', { path, file, executable, args, expectedUrl }),
        true
      )
    },
  }
}
