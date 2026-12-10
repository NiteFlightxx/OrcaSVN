<template>
  <section class="commit-failure">
    <div role="alert">
      <div class="failure-heading">
        <el-icon aria-hidden="true"><Warning /></el-icon>
        <strong>{{ $t(failure.outOfDate ? 'commitFlow.outOfDateTitle' : 'commitFlow.failureTitle') }}</strong>
      </div>
      <ul v-if="failure.paths.length" class="failure-paths">
        <li v-for="path in failure.paths" :key="path"><code>{{ path }}</code></li>
      </ul>
      <p>{{ $t(failure.outOfDate ? 'commitFlow.outOfDateHint' : 'commitFlow.failureHint') }}</p>
    </div>
    <SvnOutputDetails :text="details" />
  </section>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import SvnOutputDetails from './SvnOutputDetails.vue'
import { describeCommitFailure } from '@/utils/commitFailure'

const props = defineProps<{ details: string; workspace: string }>()
const failure = computed(() => describeCommitFailure(props.details, props.workspace))
</script>

<style scoped>
.commit-failure {
  padding: 10px 12px;
  border: 1px solid var(--md-sys-color-error);
  border-inline-start-width: 3px;
  border-radius: var(--app-radius);
  background: var(--app-color-status-error-bg);
  color: var(--md-sys-color-on-surface);
  overflow-wrap: anywhere;
}
.failure-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--app-color-status-error-text);
}
.failure-heading .el-icon { flex-shrink: 0; }
.failure-paths { margin: 6px 0; padding-inline-start: 20px; user-select: text; }
.failure-paths code { font-family: var(--app-font-family-mono); }
p { margin: 6px 0 0; }
</style>
