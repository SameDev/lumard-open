<script setup lang="ts">
defineProps<{
  open: boolean;
  projectForm: { name: string; slug: string; path: string; repositoryUrl: string; defaultBranch: string; groupPath: string };
  projectFilesToUpload: File[];
  projectError: string;
  editing: boolean;
  groupOptions: string[];
}>();

const emit = defineEmits<{ close: []; submit: []; nameInput: []; contextFilesSelected: [event: Event] }>();
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <form class="project-modal" @submit.prevent="emit('submit')">
      <div class="modal-heading">
        <div><h2>{{ editing ? 'Editar projeto' : 'Organizar um projeto' }}</h2><p>O diretório precisa existir e pertencer ao usuário atual.</p></div>
        <button class="icon-button" type="button" aria-label="Fechar" @click="emit('close')"><i class="icon-[lucide--x]" /></button>
      </div>
      <label>Nome<input v-model="projectForm.name" required placeholder="Ex.: Loja Exemplo" @input="emit('nameInput')" /></label>
      <label v-if="!editing">Slug<input v-model="projectForm.slug" required placeholder="loja-exemplo" /></label>
      <label>Grupo <small>(opcional, use / para subpastas)</small><input v-model="projectForm.groupPath" list="projectGroupOptions" placeholder="Estúdio/Clientes" /><datalist id="projectGroupOptions"><option v-for="option in groupOptions" :key="option" :value="option" /></datalist></label>
      <label>Diretório absoluto<input v-model="projectForm.path" required placeholder="/home/usuario/projetos/loja-exemplo" /></label>
      <label>Repositório do GitHub <small>(opcional)</small><input v-model="projectForm.repositoryUrl" placeholder="https://github.com/example/lumard" /></label>
      <label>Branch padrão<input v-model="projectForm.defaultBranch" placeholder="main" /></label>
      <label v-if="!editing" class="file-picker">
        <span>Arquivos de contexto <small>(opcional, até 2 MB cada)</small></span>
        <input type="file" multiple accept=".md,.txt,.json,.ts,.tsx,.js,.jsx,.py,.yml,.yaml,.csv" @change="emit('contextFilesSelected', $event)" />
        <span class="file-picker-value">{{ projectFilesToUpload.length ? `${projectFilesToUpload.length} arquivo(s) selecionado(s)` : 'Selecionar arquivos' }}</span>
      </label>
      <p v-if="projectError" class="form-error">{{ projectError }}</p>
      <div class="modal-actions">
        <button class="panel-action" type="button" @click="emit('close')">Cancelar</button>
        <button class="panel-action primary-action" type="submit"><i class="icon-[lucide--folder-plus]" /> {{ editing ? 'Salvar' : 'Criar projeto' }}</button>
      </div>
    </form>
  </div>
</template>
