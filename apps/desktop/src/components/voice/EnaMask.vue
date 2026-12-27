<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId } from "vue";
import { gazeToward, type Gaze } from "../../lib/ena.js";
import { maskPose, type EnaMood } from "../../lib/voiceStage.js";

const props = withDefaults(
  defineProps<{ stage: EnaMood; level?: number; size?: number; look?: boolean; glance?: Gaze | null }>(),
  { level: 0, size: 280, look: true, glance: null }
);

const uid = typeof useId === "function" ? useId() : "mask";
const clipLeftId = computed(() => `ena-clip-left-${uid}`);
const clipRightId = computed(() => `ena-clip-right-${uid}`);

const height = computed(() => props.size * (1270 / 916));
const pose = computed(() => maskPose(props.stage, props.level));
const root = ref<SVGSVGElement | null>(null);
const gaze = ref<Gaze>({ x: 0, y: 0 });
let pointer: Gaze | null = null;
let frame = 0;

function aim() {
  frame = 0;
  const box = root.value?.getBoundingClientRect();
  if (!pointer || !box) return;
  gaze.value = gazeToward(pointer, box);
}

function onPointerMove(event: PointerEvent) {
  pointer = { x: event.clientX, y: event.clientY };
  if (!frame) frame = requestAnimationFrame(aim);
}

onMounted(() => {
  if (props.look) window.addEventListener("pointermove", onPointerMove, { passive: true });
});
onBeforeUnmount(() => {
  window.removeEventListener("pointermove", onPointerMove);
  if (frame) cancelAnimationFrame(frame);
});

const style = computed(() => ({
  "--gx": (props.glance ?? gaze.value).x,
  "--gy": (props.glance ?? gaze.value).y,
  "--tilt": `${pose.value.tilt}deg`,
  "--tint": `var(--ena-tint-${pose.value.tint})`,
  "--eye": pose.value.eye,
  "--eye-l": pose.value.eyeLeft ?? pose.value.eye,
  "--eye-r": pose.value.eyeRight ?? pose.value.eye,
  "--mouth": pose.value.mouth,
  "--circle": pose.value.circle,
  "--square": pose.value.square
}));
</script>

<template>
  <svg
    ref="root"
    class="ena"
    :class="[`ena-${stage}`, { live: pose.live }]"
    :style="style"
    :width="size"
    :height="height"
    viewBox="0 20 916 1270"
    role="img"
    :aria-label="`Lumard: ${stage}`"
  >
    <defs>
      <clipPath :id="clipLeftId"><path d="M197,702L169,686C169,686,167.4,684.3,168,682C168.7,679.0,171,678,171,678L278,589L282,589L400,681C400,681,401,682.3,401,685C401,687,400,688,400,688L272,747L219,716L191,743L197,702" /></clipPath>
      <clipPath :id="clipRightId"><path d="M437,714L649,726L659,683C659,683,613,639,561,643C473.7,649.7,434,701,434,701C434,701,431.0,703.8,432,708C433.0,712.5,437,714,437,714" /></clipPath>
    </defs>

    <!-- Torso / Collar Foundation -->
    <g class="ena-torso">
      <path class="ena-collar-black" d="M539,1083C539,1083,602,1195,598,1197C594,1199,484,1281,474,1275C464,1269,413,1212,413,1212L340,1275L242,1188L276,1115L310,1086L539,1083" />
      <path class="ena-collar-beige" d="M256,1183L340,1259L402,1206L279,1133L256,1183M425,1206L476,1261L583,1193L556,1136L425,1206" />
      <path class="ena-collar-blue" d="M302,1131L535,1133L414,1199L302,1131" />
      <path class="ena-collar-dark" d="M313,1095L289,1116L546,1120L532,1093L313,1095" />
    </g>

    <!-- Articulated Head Assembly -->
    <g class="ena-head">
      <path class="ena-blue" d="M66,710L28,805L70,844L152,822L163,928L420,1077L415,971L537,856L422,861L424,818L387,816L470,566L257,560L257,492L151,724L66,710" />
      <path class="ena-yellow" d="M471,563L386,816L423,818L423,860L537,855L415,969L420,1077L589,994L685,572L471,563" />

      <!-- Asymmetrical Eyes -->
      <g class="ena-eyes">
        <g class="ena-blink ena-blink-left"><g class="ena-eye ena-eye-left">
          <path class="ena-eye-black" d="M197,702L169,686C169,686,167.4,684.3,168,682C168.7,679.0,171,678,171,678L278,589L282,589L400,681C400,681,401,682.3,401,685C401,687,400,688,400,688L272,747L219,716L191,743L197,702" />
          <g :clip-path="`url(#${clipLeftId})`"><path class="ena-eye-white" d="M272,609L267,731L185,681L272,609" /></g>
        </g></g>
        <g class="ena-blink ena-blink-right"><g class="ena-eye ena-eye-right">
          <path class="ena-eye-black" d="M437,714L649,726L659,683C659,683,613,639,561,643C473.7,649.7,434,701,434,701C434,701,431.0,703.8,432,708C433.0,712.5,437,714,437,714" />
          <g :clip-path="`url(#${clipRightId})`"><path class="ena-eye-white" d="M560,652L561,711L442,706C442,706,457.7,685.8,499,667C536.4,649.8,560,652,560,652" /></g>
        </g></g>
      </g>

      <polygon class="ena-mouth" points="424,860 538,855 515,892 445,897" />
      <path class="ena-hair" d="M257,493L257,561.1L682,573L562,1145L916,912L848,387L678,210L202,181L11,416L0,1308L171,1163L252,1176L283,1121L310,1089L511,1087L560,1016L420,1077L168,931L153,820L71,844L28,803L65,712L151,724M283,1121L310,1089L511,1087L560,1016L420,1077L168,931M575,1006L507,1080" />

      <polygon class="ena-spark" points="540,40 585,150 625,95" />
      <polygon class="ena-spark" points="660,70 690,165 735,120" />
      <circle class="ena-wave" cx="640" cy="105" r="30" />
    </g>

    <!-- Bauhaus Modernist Geometric Artifacts -->
    <g class="ena-bauhaus">
      <circle class="b-circle" cx="130" cy="560" r="64" />
      <rect class="b-square" x="40" y="960" width="110" height="110" />
      <polygon class="b-triangle" points="780,740 880,930 680,930" />
    </g>
  </svg>
</template>

<style scoped>
.ena {
  --ena-blue: #2c5dff;
  --ena-yellow: #ffe600;
  --ena-ink: #050505;
  --ena-white: #ffffff;
  --ena-tint-dim: var(--stone);
  --ena-tint-accent: var(--accent);
  --ena-tint-ok: var(--ok);
  --ena-tint-warn: var(--warn);
  --ena-tint-danger: var(--danger);
  display: block;
  overflow: visible;
  transition: opacity 0.3s var(--ease), filter 0.3s var(--ease);
}

.ena-torso {
  transform-box: view-box;
  transform-origin: 430px 1180px;
  transition: transform 0.4s var(--ease);
}

.ena-head {
  transform-box: view-box;
  transform-origin: 425px 1080px;
  transform: rotate(var(--tilt));
  transition: transform 0.35s var(--ease);
}

.ena-blue, .ena-collar-blue { fill: var(--ena-blue); }
.ena-yellow { fill: var(--ena-yellow); }
.ena-collar-dark { fill: #1844ce; }
.ena-collar-beige { fill: #e5d0b9; }
.ena-hair, .ena-collar-black { fill: var(--ena-ink); stroke: var(--stone); stroke-width: 1.5; vector-effect: non-scaling-stroke; }
.ena-eye-black, .ena-mouth { fill: var(--ena-ink); }
.ena-eye-white { fill: var(--ena-white); }

.ena-spark { fill: var(--stone); transition: fill 0.2s var(--ease); transform-box: fill-box; transform-origin: center; }
.live .ena-spark { fill: var(--tint); }
.ena-wave { fill: none; stroke: var(--tint); stroke-width: 4; opacity: 0; transform-box: fill-box; transform-origin: center; }

.b-circle { fill: var(--ena-blue); }
.b-square { fill: none; stroke: var(--ena-white); stroke-width: 7; }
.b-triangle { fill: var(--ena-yellow); }

.b-circle, .b-square, .b-triangle, .ena-eye, .ena-blink, .ena-mouth, .ena-eye-white {
  transform-box: fill-box;
  transform-origin: center;
}
.b-circle { transform: scale(var(--circle)); transition: transform 0.12s var(--ease); }
.b-square { transform: scale(var(--square)); transition: transform 0.12s var(--ease); }
.ena-eye-left { transform: scaleY(var(--eye-l)); transition: transform 0.18s var(--ease); }
.ena-eye-right { transform: scaleY(var(--eye-r)); transition: transform 0.18s var(--ease); transform-origin: 50% 100%; }
.ena-blink-right { transform-origin: 50% 100%; }
.ena-eye-white { translate: calc(var(--gx) * 14px) calc(var(--gy) * 8px); transition: translate 0.12s var(--ease); }
.ena-mouth { transform-origin: 50% 0; transform: scaleY(var(--mouth)); transition: transform 0.1s linear; }

/* Idle & Living Head Breathing */
.ena-idle .ena-head { animation: ena-head-idle 5.2s ease-in-out infinite; }
.ena-idle .ena-torso { animation: ena-torso-idle 5.2s ease-in-out infinite; }
.ena-idle .b-triangle { animation: ena-float-triangle 4.6s ease-in-out infinite; }
.ena-idle .b-circle { animation: ena-pulse-circle 5.2s ease-in-out infinite; }

/* Asymmetric Blinking */
.ena-idle .ena-blink-left,
.ena-listening .ena-blink-left,
.ena-curious .ena-blink-left {
  animation: ena-blink-left 5.5s infinite;
}
.ena-idle .ena-blink-right,
.ena-listening .ena-blink-right,
.ena-curious .ena-blink-right {
  animation: ena-blink-right 5.5s infinite;
}

/* State Reactions */
.ena-listening .ena-wave { animation: ena-wave 1.6s cubic-bezier(0.16, 1, 0.3, 1) infinite; }
.ena-thinking .b-triangle, .ena-responding .b-triangle { animation: ena-turn 1.2s steps(1) infinite; }
.ena-speaking .ena-spark { animation: ena-beat 0.9s ease-in-out infinite; }
.ena-speaking .ena-head { animation: ena-head-talk 0.35s ease-in-out infinite alternate; }

.ena-working .b-square { animation: ena-turn 2.4s steps(1) infinite; }
.ena-working .ena-spark, .ena-alert .ena-spark { animation: ena-beat 0.7s ease-in-out infinite; }
.ena-alert .ena-wave, .ena-error .ena-wave { animation: ena-wave 1.1s cubic-bezier(0.16, 1, 0.3, 1) infinite; }
.ena-alert .ena-head { animation: ena-alert-perk 2s ease-in-out infinite; }
.ena-happy { animation: ena-hop 0.5s ease-out 2; }
.ena-happy .ena-head { animation: ena-happy-bounce 0.5s ease-out 2; }
.ena-error { animation: ena-shake 0.4s linear 2; }
.ena-sleeping .ena-spark { animation: ena-beat 3.2s ease-in-out infinite; }
.ena-sleeping .ena-head { animation: ena-sleep-breathe 6s ease-in-out infinite; }

.ena-muted { filter: saturate(0.15); }
.ena-muted .b-square { stroke-dasharray: 16 12; }
.ena-offline { opacity: 0.35; filter: grayscale(1); }

@keyframes ena-head-idle {
  0%, 100% { transform: translateY(0) rotate(var(--tilt)); }
  50% { transform: translateY(-8px) rotate(calc(var(--tilt) + 0.8deg)); }
}
@keyframes ena-torso-idle {
  0%, 100% { transform: translateY(0); }
  50% { transform: translateY(-2px); }
}
@keyframes ena-float-triangle {
  0%, 100% { transform: translateY(0) rotate(0deg); }
  50% { transform: translateY(-8px) rotate(3deg); }
}
@keyframes ena-pulse-circle {
  0%, 100% { transform: scale(var(--circle)); }
  50% { transform: scale(calc(var(--circle) * 1.05)); }
}
@keyframes ena-head-talk {
  from { transform: translateY(0) rotate(var(--tilt)); }
  to { transform: translateY(-4px) rotate(calc(var(--tilt) + 0.6deg)); }
}
@keyframes ena-alert-perk {
  0%, 100% { transform: translateY(0) rotate(var(--tilt)); }
  50% { transform: translateY(-10px) rotate(calc(var(--tilt) - 1deg)); }
}
@keyframes ena-happy-bounce {
  40% { transform: translateY(-16px) rotate(calc(var(--tilt) - 1.5deg)); }
}
@keyframes ena-sleep-breathe {
  0%, 100% { transform: translateY(0) rotate(var(--tilt)); }
  50% { transform: translateY(6px) rotate(calc(var(--tilt) + 1deg)); }
}
@keyframes ena-blink-left {
  0%, 93%, 100% { transform: scaleY(1); }
  95.5% { transform: scaleY(0.08); }
  98% { transform: scaleY(1); }
}
@keyframes ena-blink-right {
  0%, 94%, 100% { transform: scaleY(1); }
  96.5% { transform: scaleY(0.08); }
  97.6% { transform: scaleY(0.65); }
  98.6% { transform: scaleY(0.08); }
}
@keyframes ena-wave { 0% { opacity: 0.8; transform: scale(1); } 100% { opacity: 0; transform: scale(3.5); } }
@keyframes ena-turn { 0% { transform: rotate(0deg); } 34% { transform: rotate(120deg); } 67% { transform: rotate(240deg); } }
@keyframes ena-hop { 40% { translate: 0 -6%; } }
@keyframes ena-shake { 25% { translate: -2% 0; } 75% { translate: 2% 0; } }
@keyframes ena-beat { 50% { transform: scale(1.3); } }

@media (prefers-reduced-motion: reduce) {
  .ena, .ena * { animation: none !important; transition: none !important; }
}
</style>
