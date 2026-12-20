<script setup lang="ts">
import { computed } from 'vue'
import { serviceLanguage } from './serviceLanguage'

const props = defineProps<{ kind: string; command?: string }>()
const language = computed(() => serviceLanguage(props.kind, props.command))
</script>

<template>
  <i class="tech" :class="language.icon" :title="language.title" role="img" :aria-label="language.title">
    <Icon v-if="!language.icon" n="Terminal" />
    <img v-else :src="'/devicon/' + language.icon + '.svg'" alt="" draggable="false" />
  </i>
</template>

<style scoped>
.tech { display: grid; place-items: center; flex: 0 0 17px; height: 18px; }
img { display: block; width: 16px; height: 16px; pointer-events: none; }
.java img, .go img, .php img { transform: scale(1.2); }
.javascript img, .typescript img { border-radius: 3px; }
.rust img { filter: var(--rust-filter, none); }
.java img { filter: var(--java-filter, none); }
</style>
