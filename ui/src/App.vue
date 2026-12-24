<script setup lang="ts">
import { onMounted } from 'vue'
import ChatView from '@/components/ChatView.vue'
import PairDialog from '@/components/PairDialog.vue'
import ProfileDialog from '@/components/ProfileDialog.vue'
import ScreenshotEditor from '@/components/ScreenshotEditor.vue'
import SettingsDialog from '@/components/SettingsDialog.vue'
import Sidebar from '@/components/Sidebar.vue'
import ToolsModal from '@/components/ToolsModal.vue'
import TransferDrawer from '@/components/TransferDrawer.vue'
import { useAppStore } from '@/stores/app'

const store = useAppStore()

onMounted(() => {
  void store.init()
})
</script>

<template>
  <div class="flex h-screen w-screen overflow-hidden bg-canvas text-foreground">
    <Sidebar />
    <ChatView />
    <TransferDrawer />
    <PairDialog />
    <ProfileDialog />
    <ScreenshotEditor />
    <SettingsDialog />
    <ToolsModal />
  </div>
</template>
