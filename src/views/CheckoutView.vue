<template>
  <div class="checkout-view">
    <el-card class="checkout-card animate-fade-in">
      <template #header>
        <div class="card-header">
          <span class="card-title">
            <el-icon><Download /></el-icon>
            {{ $t('checkout.title') }}
          </span>
        </div>
      </template>

      <el-form
        :model="form"
        label-width="120px"
        class="checkout-form"
        label-position="left"
        require-asterisk-position="right"
      >
        <el-form-item :label="$t('checkout.repositoryUrl')" required class="form-item">
          <el-input
            v-model="form.url"
            :placeholder="$t('checkout.repositoryUrlPlaceholder')"
            class="checkout-control"
            clearable
          >
            <template #prefix>
              <el-icon><Link /></el-icon>
            </template>
          </el-input>
        </el-form-item>

        <el-form-item :label="$t('checkout.targetDirectory')" required class="form-item">
          <el-input
            v-model="form.path"
            :placeholder="$t('checkout.selectTargetDirectory')"
            class="checkout-control"
            clearable
          >
            <template #prefix>
              <el-icon><Folder /></el-icon>
            </template>
            <template #append>
              <el-button @click="selectDirectory">
                <el-icon><FolderOpened /></el-icon>
                {{ $t('common.browse') }}
              </el-button>
            </template>
          </el-input>
        </el-form-item>

        <el-form-item :label="$t('checkout.revision')" class="form-item">
          <el-input
            v-model.number="form.revision"
            type="number"
            :placeholder="$t('checkout.revisionPlaceholder')"
            class="checkout-control revision-control"
            clearable
          >
            <template #prefix>
              <el-icon><PriceTag /></el-icon>
            </template>
          </el-input>
        </el-form-item>

        <el-form-item :label="$t('appFlow.checkoutDepth')">
          <el-select v-model="form.depth" :disabled="loading" class="checkout-control">
            <el-option v-for="depth in depths" :key="depth" :value="depth" :label="$t('appFlow.depth_' + depth)" />
          </el-select>
          <el-checkbox v-model="form.ignoreExternals" :disabled="loading">{{ $t('appFlow.ignoreExternals') }}</el-checkbox>
        </el-form-item>

        <el-form-item class="form-actions">
          <el-button type="primary" @click="doCheckout" :loading="loading" size="large">
            <el-icon><Download /></el-icon>
            {{ $t('checkout.startCheckout') }}
          </el-button>
          <el-button @click="resetForm" size="large">
            <el-icon><RefreshLeft /></el-icon>
            {{ $t('common.reset') }}
          </el-button>
        </el-form-item>
      </el-form>

      <div v-if="output" class="output-area animate-fade-in">
        <div class="output-header">
          <span class="output-title">
            <el-icon><Document /></el-icon>
            {{ $t('checkout.output') }}
          </span>
          <el-tag :type="outputSucceeded ? 'success' : 'danger'" size="small">
            {{ outputSucceeded ? $t('common.success') : $t('common.error') }}
          </el-tag>
        </div>
        <el-input v-model="output" type="textarea" :rows="10" readonly class="output-textarea" />
      </div>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import { useWorkflowStore } from '@/stores/workflows'
import { useWorkspace } from '@/composables/useWorkspace'
import { ref, reactive } from 'vue'
import { useRouter } from 'vue-router'
import { svnCheckout, type CheckoutDepth } from '@/api/svn'
import { open } from '@tauri-apps/plugin-dialog'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
const router = useRouter()
const operationFlow = useWorkflowStore()
const { loadWorkspace } = useWorkspace()
const depths: CheckoutDepth[] = ['infinity', 'immediates', 'files', 'empty']

const form = reactive({
  url: '',
  path: '',
  revision: undefined as number | undefined,
  depth: 'infinity' as CheckoutDepth,
  ignoreExternals: false,
})

const loading = ref(false)
const output = ref('')
const outputSucceeded = ref(false)

const selectDirectory = async () => {
  const selected = await open({
    directory: true,
    multiple: false,
    title: t('dialog.selectTargetDirectory'),
  })

  if (selected) {
    form.path = Array.isArray(selected) ? selected[0] : selected
  }
}

const doCheckout = async () => {
  if (operationFlow.busy || !form.url.trim() || !form.path.trim()) {
    return
  }

  loading.value = true
  output.value = ''
  outputSucceeded.value = false
  const request = { ...form, url: form.url.trim(), path: form.path.trim() }

  try {
    const result = await operationFlow.perform(
      t('common.checkout'),
      () => svnCheckout(request.url, request.path, request.revision, request.depth, request.ignoreExternals),
      true,
      false
    )
    output.value = result.output
    outputSucceeded.value = true

    if (await loadWorkspace(request.path)) await router.push({ name: 'workspace' })
  } catch (err) {
    output.value = `${t('common.error')}：${err}`
    outputSucceeded.value = false
  } finally {
    loading.value = false
  }
}

const resetForm = () => {
  form.url = ''
  form.path = ''
  form.revision = undefined
  form.depth = 'infinity'
  form.ignoreExternals = false
  output.value = ''
  outputSucceeded.value = false
}
</script>

<style scoped>
.checkout-view {
  max-width: 800px;
  margin: 0 auto;
  background: var(--md-sys-color-surface);
}

.checkout-card {
  border-radius: var(--app-radius-lg);
  background: var(--md-sys-color-surface);
}

.card-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
}

.card-title {
  display: inline-flex;
  align-items: center;
  gap: var(--app-spacing-sm);
  font-weight: 700;
}

.checkout-form {
  margin-top: var(--app-spacing-md);
}

.checkout-form :deep(.el-form-item__label) {
  position: relative;
  display: block;
  overflow: hidden;
  padding-right: 20px;
  line-height: 32px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.checkout-form :deep(.el-form-item.is-required .el-form-item__label::before) {
  display: none;
}

.checkout-form :deep(.el-form-item.is-required .el-form-item__label::after) {
  content: '*';
  margin-left: 5px;
  color: var(--el-color-danger);
}

.form-item {
  margin-bottom: var(--app-spacing-lg);
}

.checkout-control {
  width: 520px;
  max-width: 100%;
}

.revision-control {
  width: 240px;
}

.form-actions {
  margin-bottom: 0;
  margin-top: var(--app-spacing-lg);
}

.output-area {
  margin-top: var(--app-spacing-lg);
  border: 1px solid var(--md-sys-color-outline-variant);
  border-radius: var(--app-radius-md);
  overflow: hidden;
}

.output-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--app-spacing) var(--app-spacing-md);
  background: var(--el-fill-color-light);
  border-bottom: 1px solid var(--md-sys-color-outline-variant);
}

.output-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  font-size: var(--app-font-size-label);
  color: var(--el-text-color-regular);
}

.output-textarea {
  font-family: var(--app-font-family-mono);
}

:deep(.output-textarea .el-textarea__inner) {
  border: none;
  border-radius: 0;
  padding: var(--app-spacing-md);
}

@media (max-width: 640px) {
  .checkout-view {
    padding: 0 var(--app-spacing);
  }

  .checkout-form :deep(.el-form-item) {
    flex-direction: column;
  }

  .checkout-form :deep(.el-form-item__label) {
    text-align: left;
    padding-bottom: 4px;
    width: 100% !important;
  }

  .checkout-control,
  .revision-control {
    width: 100%;
  }

  .form-actions {
    display: flex;
    flex-direction: column;
  }

  .form-actions .el-button {
    width: 100%;
  }
}
</style>
