import { reactive, watch } from 'vue'
import { detectSystemLocale } from '@/i18n'
import type { SvnUpdatePolicy } from '@/api/svn'

export const appearancePalettes = ['liquid-glass', 'ocean', 'iris', 'forest', 'sand', 'rose'] as const
export type AppearancePalette = typeof appearancePalettes[number]

export interface AppSettings {
  svnPath: string
  encoding: string
  logLimit: number
  theme: 'light' | 'dark' | 'auto'
  palette: AppearancePalette
  language: string
  gitignoreEnabled: boolean
  updatePolicy: SvnUpdatePolicy
  conflictRuleWorkspaces: string[]
  hideUnstagedBinaries: boolean
  autoDeleteMissingOnCommit: boolean
  mergeToolPath: string
  mergeToolArgs: string
}

const STORAGE_KEY = 'orcasvn-settings'

const defaults: AppSettings = {
  svnPath: '',
  encoding: 'utf-8',
  logLimit: 50,
  theme: 'auto',
  palette: 'liquid-glass',
  language: detectSystemLocale(),
  gitignoreEnabled: false,
  updatePolicy: { recommended: true, mergeSamePathAdds: true, adoptUnversioned: true },
  conflictRuleWorkspaces: [],
  hideUnstagedBinaries: false,
  autoDeleteMissingOnCommit: false,
  mergeToolPath: '',
  mergeToolArgs: '["{base}", "{mine}", "{theirs}", "{merged}"]',
}

function loadSettings(): AppSettings {
  try {
    const stored = localStorage.getItem(STORAGE_KEY)
    if (stored) {
      const { palette, updatePolicy, conflictRuleWorkspaces, ...saved } = JSON.parse(stored)
      return {
        ...defaults,
        ...Object.fromEntries(Object.entries(saved).filter(([key]) =>
          Object.prototype.hasOwnProperty.call(defaults, key)
        )),
        updatePolicy: {
          recommended: updatePolicy?.recommended !== false,
          mergeSamePathAdds: updatePolicy?.mergeSamePathAdds !== false,
          adoptUnversioned: updatePolicy?.adoptUnversioned !== false,
        },
        conflictRuleWorkspaces: Array.isArray(conflictRuleWorkspaces)
          ? conflictRuleWorkspaces.filter((path): path is string => typeof path === 'string')
          : [],
        palette: appearancePalettes.find(option => option === palette) ?? defaults.palette,
      }
    }
  } catch {
    // ignore parse errors
  }
  return { ...defaults, updatePolicy: { ...defaults.updatePolicy }, conflictRuleWorkspaces: [] }
}

const settings = reactive<AppSettings>(loadSettings())

watch(
  () => ({ ...settings, updatePolicy: { ...settings.updatePolicy } }),
  (val) => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(val))
  },
  { deep: true }
)

export function useSettings() {
  function updateSettings(partial: Partial<AppSettings>) {
    Object.assign(settings, partial)
  }

  function resetSettings() {
    Object.assign(settings, defaults, { updatePolicy: { ...defaults.updatePolicy }, conflictRuleWorkspaces: [] })
  }

  return { settings, updateSettings, resetSettings }
}
