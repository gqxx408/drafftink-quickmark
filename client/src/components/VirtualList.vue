<script setup lang="ts" generic="T">
/**
 * 轻量虚拟滚动（M5）：只渲染视口内行 + overscan，支撑 §5.3「单场 ≤2000 人」规模。
 * 无外部依赖，固定行高；slot 暴露 item 与 index。
 */
import { computed, ref } from "vue";

const props = withDefaults(
  defineProps<{
    items: T[];
    itemHeight: number;
    height?: number;
    overscan?: number;
    keyField?: string;
  }>(),
  { height: 420, overscan: 6, keyField: "id" },
);

const scrollTop = ref(0);
const totalHeight = computed(() => props.items.length * props.itemHeight);
const startIndex = computed(() =>
  Math.max(0, Math.floor(scrollTop.value / props.itemHeight) - props.overscan!),
);
const endIndex = computed(() =>
  Math.min(
    props.items.length,
    Math.ceil((scrollTop.value + props.height!) / props.itemHeight) + props.overscan!,
  ),
);
const visible = computed(() =>
  props.items.slice(startIndex.value, endIndex.value).map((item, i) => ({
    item,
    index: startIndex.value + i,
  })),
);

function onScroll(e: Event) {
  scrollTop.value = (e.target as HTMLElement).scrollTop;
}
function rowKey(index: number): string | number {
  const item = props.items[index] as Record<string, unknown>;
  const v = item?.[props.keyField!];
  return typeof v === "string" || typeof v === "number" ? v : index;
}
</script>

<template>
  <div class="virtual-list" :style="{ height: `${height}px` }" @scroll="onScroll">
    <div class="virtual-spacer" :style="{ height: `${totalHeight}px` }">
      <div
        v-for="row in visible"
        :key="rowKey(row.index)"
        class="virtual-row"
        :style="{ top: `${row.index * itemHeight}px`, height: `${itemHeight}px` }"
      >
        <slot :item="row.item" :index="row.index" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.virtual-list { overflow-y: auto; border: 1px solid var(--line); border-radius: 6px; }
.virtual-spacer { position: relative; width: 100%; }
.virtual-row { position: absolute; left: 0; right: 0; }
</style>
