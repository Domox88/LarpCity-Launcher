(() => {
  let reqId = 1;
  const pending = new Map();

  function invoke(cmd, args = {}) {
    return new Promise((resolve, reject) => {
      const id = reqId++;
      pending.set(id, { resolve, reject });
      window.ipc.postMessage(JSON.stringify({ id, cmd, args }));
    });
  }

  window.__larpResponse = (msg) => {
    const p = pending.get(msg.id);
    if (!p) return;
    pending.delete(msg.id);
    if (msg.ok) p.resolve(msg.data);
    else p.reject(typeof msg.data === 'string' ? msg.data : JSON.stringify(msg.data));
  };

  const SVG_PLAY = `<svg viewBox="0 0 16 16" width="14" height="14" fill="currentColor"><path d="M4 2.8v10.4a.8.8 0 0 0 1.22.68l8.6-5.2a.8.8 0 0 0 0-1.36l-8.6-5.2A.8.8 0 0 0 4 2.8Z"/></svg>`;
  const SVG_STOP = `<svg viewBox="0 0 16 16" width="13" height="13" fill="currentColor"><rect x="3" y="3" width="10" height="10" rx="1.8"/></svg>`;
  const SVG_DL = `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.5v8m0 0l-3-3m3 3l3-3M2.5 12.5v.5a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-.5"/></svg>`;
  const SVG_FOLDER = `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4.5A1.5 1.5 0 0 1 3.5 3h2.8l1.4 1.5h4.8A1.5 1.5 0 0 1 14 6v5.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7Z"/></svg>`;
  const SVG_CHECK = `<svg viewBox="0 0 14 14" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 7.2L5.6 10.2L11.5 3.8"/></svg>`;
  const SVG_DOT = `<svg viewBox="0 0 14 14" width="10" height="10" fill="currentColor"><circle cx="7" cy="7" r="2.6"/></svg>`;

  const FPS_PRESETS = ['default', '30', '40', '45', '50', '60', '72', '75', '90', '120', '144', '165', '240'];
  const BUDGET_PRESETS = ['default', '1500', '2000', '2500', '3000', '3500', '4000', '4500', '5000', '6000'];

  let state = {
    launcherVersion: 'v1.0.0',
    launcherUpdate: null,
    config: null,
    status: null,
    graphics: {},
    hardware: null,
    buildTools: null,
    updates: null,
    running: false,
    settingsOpen: false,
    logs: [],
    logFilter: 'all',
    clMode: 'combined',
    busy: false,
  };

  // Graphics definitions (VILauncher horizontal row style: switches for on/off, dropdowns for multi-choice)
  const GFX_DISPLAY = [
    { key: 'resolution', title: 'Output resolution', desc: 'Target window / fullscreen display resolution.', type: 'select', opts: ['default','1920x1080','2560x1440','3440x1440','3840x2160','1664x936','1280x720'] },
    { key: 'upscaler', title: 'Upscaler', desc: 'DLSS recommended on NVIDIA GPUs; FSR works on any card.', type: 'select', opts: ['default','dlss','fsr','off','dittosr'] },
    { key: 'upscaler_mode', title: 'Upscaler mode', desc: 'Balances internal render resolution against FPS.', type: 'select', opts: ['default','native','ultra quality','quality','balanced','performance','ultra performance'] },
    { key: 'upscaler_sharpening', title: 'Upscaler sharpening', desc: 'Post-upscale sharpening intensity.', type: 'select', opts: ['default','off','0.1','0.2','0.3','0.4','0.5','0.6','0.7','0.8','0.9','1'] },
  ];

  const GFX_FG = [
    { key: 'frame_generation', title: 'Frame generation', desc: 'Generates intermediate frames to double smoothness.', type: 'select', opts: ['default','off','2x','3x','4x'] },
    { key: 'frame_generator', title: 'Frame generator backend', desc: 'Choose DLSS FG (RTX 40/50 or RTX 30 + MFG) or FSR FG.', type: 'select', opts: ['default','dlss','fsr','mvfg','ditto'] },
    { key: 'reflex', title: 'NVIDIA Reflex', desc: 'Reduces input latency (required for DLSS Frame Generation).', type: 'select', opts: ['default','off','on','boost'] },
  ];

  const GFX_VISUAL = [
    { key: 'texture_detail', title: 'Texture detail', desc: '1 level down saves significant VRAM on 8–10 GB cards.', type: 'select', opts: ['default','full','1 level down','2 levels down'] },
    { key: 'taa', title: 'Game TAA', desc: 'Default disables native TAA automatically when DLSS is active.', type: 'select', opts: ['default','0','1','2'] },
    { key: 'exposure', title: 'Exposure offset (EV)', desc: 'Adjusts overall scene brightness.', type: 'select', opts: ['default','-1.0','-0.5','-0.25','0.0','+0.25','+0.5','+1.0'] },
    { key: 'motion_blur', title: 'Motion blur', desc: 'Camera & object motion blur during movement.', type: 'toggle', onVal: 'on', offVal: 'off' },
    { key: 'first_person', title: 'First-person mode (F7)', desc: 'Starts directly in first-person camera perspective.', type: 'toggle', onVal: 'on', offVal: 'off' },
  ];

  const GRAPHICS_PRESETS = {
    rtx10gb: {
      resolution: '1920x1080', upscaler: 'dlss', upscaler_mode: 'quality', upscaler_sharpening: 'default',
      frame_generation: '2x', frame_generator: 'dlss', reflex: 'on', texture_detail: '1 level down', motion_blur: 'off', taa: 'default',
    },
    quality1440: {
      resolution: '2560x1440', upscaler: 'dlss', upscaler_mode: 'quality', upscaler_sharpening: '0.3',
      frame_generation: '2x', frame_generator: 'dlss', reflex: 'on', texture_detail: 'full', motion_blur: 'off', taa: 'default',
    },
    lowvram: {
      resolution: '1920x1080', upscaler: 'dlss', upscaler_mode: 'balanced', upscaler_sharpening: '0.3',
      frame_generation: 'off', frame_generator: 'default', reflex: 'boost', texture_detail: '2 levels down', motion_blur: 'off', taa: 'default',
    },
  };

  // Launch options: Toggles for every boolean switch, dropdowns only for multi-choice!
  const ENV_ENGINE_ITEMS = [
    { key: 'LARP_MFG_UNLOCKER', title: 'MFG Unlocker (RTX 30 DLSS-FG)', desc: 'Loads mfg\\winmm.dll + Streamline backend for DLSS Frame Generation on RTX 30.', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_SETTLE_AT_PRESENT', title: 'Settle at Present (Flicker Fix)', desc: 'Eliminates black texture flashes with Streamline FG at minimal FPS cost (PR #2665).', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_AUDIO_LOCK', title: 'Lock audio heap', desc: 'Prevents XMA audio crackle & thread starvation.', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_KEEP_DRAWN_PIPELINES', title: 'Keep drawn pipelines resident', desc: 'Keeps used shaders/pipelines warm in RAM from the 2nd launch onward.', type: 'toggle', onVal: 'default', offVal: '0' },
    { key: 'LARP_SKIP_BINK', title: 'Skip Bink videos', desc: 'Skips Bink video cutscenes/overlays at startup.', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_GPU_TIMING', title: 'Strict GPU timing (Debug sync)', desc: 'Heavy FPS cost — only enable when debugging GPU submission races.', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_HDR', title: 'HDR10 output', desc: 'Enables HDR10 swapchain output (HDR monitors only).', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_FG_BACKEND', title: 'Frame Gen backend', desc: 'Auto selects Streamline automatically when MFG Unlocker is active.', type: 'select', opts: [['auto','Auto'],['streamline','Streamline'],['ngx','NGX Native']] },
    { key: 'LARP_SUBRENDER_WORKERS', title: 'Render recording threads', desc: 'Default is 8; 5 matches the native Xbox thread count.', type: 'select', opts: [['default','Default (8)'],['4','4'],['5','5 (Native Title)'],['6','6'],['8','8'],['10','10'],['12','12']] },
    { key: 'LARP_DLSS_PRESET', title: 'DLSS transformer preset', desc: 'Preset M is the default on recent DLSS DLLs.', type: 'select', opts: [['default','Default (M)'],['M','M (Latest)'],['L','L'],['K','K'],['J','J']] },
  ];

  const ENV_INPUT_ITEMS = [
    { key: 'LARP_DS_TRIGGERS', title: 'DualSense adaptive triggers', desc: 'Enables PS5 trigger resistance & vehicle R2 notch.', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_TRAINER', title: 'Built-in trainer menu (F10)', desc: 'Shows the trainer controls tab inside the F10 overlay.', type: 'toggle', onVal: '1', offVal: '0' },
    { key: 'LARP_CONTROLS', title: 'Input mode', desc: 'Auto switches seamlessly between keyboard+mouse and gamepad.', type: 'select', opts: [['auto','Auto'],['mnk','Mouse & Keyboard'],['pad','Gamepad Only']] },
    { key: 'LARP_PROMPTS', title: 'Button prompt icons', desc: 'Choose which button glyphs appear in-game.', type: 'select', opts: [['auto','Auto'],['xbox','Xbox'],['playstation','PlayStation'],['keys','PC Keyboard Keys']] },
    { key: 'LARP_MOUSE_CAMERA', title: 'Mouse camera mode', desc: 'Direct 1:1 raw mouse look vs emulated controller stick.', type: 'select', opts: [['direct','Direct 1:1 (Recommended)'],['stick','Emulated Stick']] },
    { key: 'LARP_MAP_MOUSE', title: 'World map mouse', desc: 'Full mouse pan & zoom on the pause map or scroll wheel only.', type: 'select', opts: [['on','Full Mouse (on)'],['wheel','Wheel Zoom Only'],['0','Off']] },
  ];

  const $ = (id) => document.getElementById(id);

  let toastTimer = null;
  function toast(msg, kind = 'ok') {
    const el = $('toast');
    el.textContent = msg;
    el.className = `toast ${kind}`;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add('hidden'), 3400);
  }

  function setProgress(percent, text) {
    const wrap = $('global-progress');
    if (!percent && !text) {
      wrap.classList.add('hidden');
      return;
    }
    wrap.classList.remove('hidden');
    $('progress-fill').style.width = `${Math.min(100, Math.max(0, percent))}%`;
    $('progress-pct').textContent = `${percent}%`;
    $('progress-text').textContent = text || '';
    if (percent >= 100) setTimeout(() => wrap.classList.add('hidden'), 2600);
  }

  function openSettings(open) {
    state.settingsOpen = open;
    $('view-main').classList.toggle('hidden', open);
    $('view-settings').classList.toggle('hidden', !open);
    $('btn-toggle-settings').classList.toggle('active', open);
  }

  window.__larpEvent = (ev) => {
    if (ev.event === 'hardware') {
      const prevTrack = state.hardware ? state.hardware.recommended_track : null;
      state.hardware = ev.data;
      renderHardware();
      renderAll();
      // If Auto GPU track detected AMD (or changed), immediately refresh updates for that track
      if (
        state.config &&
        (state.config.gpu_track || 'auto') === 'auto' &&
        ev.data &&
        ev.data.recommended_track &&
        ev.data.recommended_track !== prevTrack &&
        state.config.auto_check_updates
      ) {
        doCheckUpdates(true);
      }
    } else if (ev.event === 'config_autotuned') {
      state.config = ev.data;
      renderAll();
      toast(`Auto-tuned stream budget (${ev.data.stream_budget} MB) for your GPU`);
    } else if (ev.event === 'build_tools') {
      state.buildTools = ev.data;
      renderBuildTools();
    } else if (ev.event === 'launcher_update') {
      state.launcherUpdate = ev.data;
      renderLauncherUpdate();
    } else if (ev.event === 'progress') {
      setProgress(ev.data.percent, ev.data.text);
    } else if (ev.event === 'log') {
      appendLogLine(ev.data);
    } else if (ev.event === 'playtime_tick') {
      if (state.config && ev.data) {
        state.config.total_playtime_secs = ev.data.total_playtime_secs || 0;
        state.config.last_session_secs = ev.data.last_session_secs || 0;
        renderPlaytime(ev.data.live_session_secs || 0);
      }
    } else if (ev.event === 'game_exited') {
      state.running = false;
      if (ev.data && ev.data.config) state.config = ev.data.config;
      if (ev.data && ev.data.status) state.status = ev.data.status;
      if (ev.data && ev.data.graphics) state.graphics = ev.data.graphics;
      renderAll();
      toast(`Game exited (code ${ev.data.code})`, ev.data.code === 0 ? 'ok' : 'err');
    }
  };

  function renderRowListHtml(items, clsPrefix) {
    return items.map(item => {
      if (item.type === 'toggle') {
        return `
          <div class="s-row">
            <div class="s-info">
              <div class="s-title">${esc(item.title)} <code>${esc(item.key)}</code></div>
              <div class="s-desc">${esc(item.desc)}</div>
            </div>
            <label class="switch">
              <input type="checkbox" class="${clsPrefix}-toggle" data-key="${esc(item.key)}" data-on="${esc(item.onVal)}" data-off="${esc(item.offVal)}" />
              <span class="slider"></span>
            </label>
          </div>
        `;
      }
      const optsHtml = item.opts.map(o => {
        const [v, t] = Array.isArray(o) ? o : [o, o];
        return `<option value="${esc(v)}">${esc(t)}</option>`;
      }).join('');
      return `
        <div class="s-row">
          <div class="s-info">
            <div class="s-title">${esc(item.title)} <code>${esc(item.key)}</code></div>
            <div class="s-desc">${esc(item.desc)}</div>
          </div>
          <select class="input select compact-sel ${clsPrefix}-select" data-key="${esc(item.key)}">
            ${optsHtml}
          </select>
        </div>
      `;
    }).join('');
  }

  function buildDynamicForms() {
    $('gfx-display-rows').innerHTML = renderRowListHtml(GFX_DISPLAY, 'gfx');
    $('gfx-fg-rows').innerHTML = renderRowListHtml(GFX_FG, 'gfx');
    $('gfx-visual-rows').innerHTML = renderRowListHtml(GFX_VISUAL, 'gfx');
    $('env-engine-rows').innerHTML = renderRowListHtml(ENV_ENGINE_ITEMS, 'env');
    $('env-input-rows').innerHTML = renderRowListHtml(ENV_INPUT_ITEMS, 'env');
  }

  function renderAll() {
    const cfg = state.config;
    const st = state.status;
    if (!cfg || !st) return;

    // Hero badges & metrics
    const resolvedTrack = getResolvedTrack();
    $('hero-track-label').textContent = formatTrackLabel(resolvedTrack);
    $('hero-version-badge').textContent = st.larp_exe_exists ? (st.installed_version || 'Installed') : 'Not Installed';
    $('hero-channel-label').textContent = cfg.release_channel === 'experimental' ? 'Experimental' : 'Stable';
    $('metric-fps').textContent = st.last_avg_fps ? `${st.last_avg_fps} fps` : '-- fps';
    $('metric-vram').textContent = st.last_vram_mb ? `${(st.last_vram_mb / 1024).toFixed(1)} GB` : '-- GB';
    $('metric-profile').textContent = cfg.console_profile === 'series-x' ? 'Series X' : 'Series S';
    $('metric-pipelines').textContent = st.cache_pipelines_count.toLocaleString();
    renderPlaytime();

    const tbDot = $('tb-status-dot');
    const liveDot = $('tab-live-dot');
    const playBtn = $('btn-play');
    const playSplit = $('play-split');
    const playCaret = $('btn-play-menu');
    playBtn.disabled = state.busy;
    playCaret.disabled = state.busy;
    $('btn-hero-update').disabled = state.busy;

    const canPlay = !state.running && st.larp_exe_exists && st.game_exe_exists;
    playCaret.classList.toggle('hidden', !canPlay);
    playSplit.classList.toggle('has-caret', canPlay);
    if (!canPlay) closePlayMenu();

    if (state.running) {
      playBtn.classList.add('running');
      $('play-ico').innerHTML = SVG_STOP;
      $('play-label').textContent = 'Stop';
      tbDot.className = 'tb-dot running';
      liveDot.classList.remove('hidden');
      $('hero-caption').textContent = 'LarpCity is running · Watch live output in the Activity tab.';
    } else if (!st.larp_exe_exists) {
      playBtn.classList.remove('running');
      $('play-ico').innerHTML = SVG_DL;
      const latestTag = state.updates && state.updates.latest_version && state.updates.latest_version !== 'None'
        ? ` ${state.updates.latest_version}` : '';
      $('play-label').textContent = `Install${latestTag}`;
      tbDot.className = 'tb-dot';
      liveDot.classList.add('hidden');
      $('hero-caption').textContent = `Downloads the official Windows FULL package into ${cfg.larp_dir}`;
    } else if (!st.game_exe_exists) {
      playBtn.classList.remove('running');
      $('play-ico').innerHTML = SVG_FOLDER;
      $('play-label').textContent = 'Select Game Folder';
      tbDot.className = 'tb-dot';
      liveDot.classList.add('hidden');
      $('hero-caption').textContent = 'LarpCity is installed! Select your game directory (game_scarlett_master.exe) to play.';
    } else {
      playBtn.classList.remove('running');
      $('play-ico').innerHTML = SVG_PLAY;
      $('play-label').textContent = 'Play';
      tbDot.className = 'tb-dot ready';
      liveDot.classList.add('hidden');
      const actProf = cfg.active_profile && (cfg.profiles || []).some(p => p.name.toLowerCase() === cfg.active_profile.toLowerCase())
        ? `Profile: ${cfg.active_profile} · `
        : '';
      $('hero-caption').textContent = `Ready · ${actProf}${cfg.console_profile === 'series-x' ? 'Xbox Series X' : 'Xbox Series S'} · ${cfg.frame_rate === 'default' ? 'Default' : cfg.frame_rate + ' FPS'} · Stream budget ${cfg.stream_budget === 'default' ? 'Default' : cfg.stream_budget + ' MB'}`;
    }

    // First-run onboarding banner
    const showSetup = !st.larp_exe_exists || !st.game_exe_exists || !st.vc_redist_ok;
    $('setup-banner').classList.toggle('hidden', !showSetup);
    $('step-larp').classList.toggle('done', st.larp_exe_exists);
    $('step-larp-num').innerHTML = st.larp_exe_exists ? SVG_CHECK : '1';
    $('step-larp-desc').textContent = st.larp_exe_exists
      ? `Installed (${st.installed_version})`
      : `Downloads official ${cfg.release_channel} FULL package into ${cfg.larp_dir}`;
    $('btn-step-install').textContent = st.larp_exe_exists ? 'Reinstall' : 'Install Now';
    $('btn-step-install').disabled = state.busy;

    $('step-game').classList.toggle('done', st.game_exe_exists);
    $('step-game-num').innerHTML = st.game_exe_exists ? SVG_CHECK : '2';
    $('step-game-desc').innerHTML = st.game_exe_exists
      ? `Verified: <code>${esc(cfg.game_dir)}</code>`
      : 'Choose the folder containing your <code>game_scarlett_master.exe</code>.';
    $('vcredist-warn').classList.toggle('hidden', st.vc_redist_ok);

    // Overview Details card
    $('det-version').textContent = st.larp_exe_exists
      ? `${st.installed_version}${st.installed_commit ? ' @ ' + st.installed_commit : ''}`
      : 'Not installed yet';
    $('det-larp-dir').textContent = cfg.larp_dir || 'Not set';
    $('det-game-dir').textContent = cfg.game_dir || 'Not set';

    // Settings page paths & status
    const sel = $('sel-detected-larp');
    const folders = [...new Set([cfg.larp_dir, ...(st.detected_larp_folders || [])].filter(Boolean))];
    sel.innerHTML = folders.map(p => `<option value="${esc(p)}" ${p === cfg.larp_dir ? 'selected' : ''}>${esc(p)}</option>`).join('');
    $('lbl-larp-path').textContent = st.larp_exe_exists
      ? `Verified · ${st.installed_version}${st.installed_commit ? ' @ ' + st.installed_commit : ''}`
      : 'Not installed yet — click Install on the main screen to download here';

    $('inp-game-dir').value = cfg.game_dir || '';
    const gCheck = $('lbl-game-check');
    if (st.game_exe_exists) {
      gCheck.innerHTML = `${SVG_CHECK}<span>game_scarlett_master.exe verified</span>`;
      gCheck.className = 'status-line ok';
    } else {
      gCheck.innerHTML = `${SVG_DOT}<span>No valid folder chosen</span>`;
      gCheck.className = 'status-line err';
    }

    const vcPill = $('set-vcredist-pill');
    vcPill.textContent = st.vc_redist_ok ? 'Installed' : 'Missing';
    vcPill.className = `pill ${st.vc_redist_ok ? 'ok' : 'warn'}`;
    $('btn-set-vcredist').classList.toggle('hidden', st.vc_redist_ok);

    // Quick profile pills (Overview)
    const gfx = state.graphics || {};
    const pills = [
      ['Profile', cfg.console_profile === 'series-x' ? 'Series X' : 'Series S', 'launch'],
      ['FPS Cap', cfg.frame_rate === 'default' ? 'Default' : `${cfg.frame_rate} FPS`, 'launch'],
      ['Stream Budget', cfg.stream_budget === 'default' ? 'Default' : `${cfg.stream_budget} MB`, 'launch'],
      ['Upscaler', `${(gfx.upscaler || 'default').toUpperCase()} ${gfx.upscaler_mode && gfx.upscaler_mode !== 'default' ? gfx.upscaler_mode : ''}`.trim(), 'graphics'],
      ['Frame Gen', gfx.frame_generation && gfx.frame_generation !== 'default' ? gfx.frame_generation : 'default', 'graphics'],
      ['Settle@Present', cfg.env_flags?.LARP_SETTLE_AT_PRESENT === '1' ? 'On' : 'Off', 'launch'],
    ];
    $('quick-profile-strip').innerHTML = pills.map(([k, v, tab]) => `
      <button class="quick-pill" data-jump="${tab}">
        <span>${esc(k)}</span><strong>${esc(v)}</strong>
      </button>
    `).join('');
    document.querySelectorAll('.quick-pill').forEach(b => {
      b.onclick = () => document.querySelector(`.tab[data-tab="${b.dataset.jump}"]`)?.click();
    });

    // Overview checklist
    const checks = [
      [st.larp_exe_exists, 'LarpCity Binary', st.larp_exe_exists ? st.installed_version : 'Not installed'],
      [st.game_exe_exists, 'Game Dump', st.game_exe_exists ? 'game_scarlett_master.exe ready' : 'Not configured'],
      [st.has_agility_sdk && st.has_shader_replace, 'Runtime SDK & Shaders', st.has_agility_sdk && st.has_shader_replace ? 'D3D12 Agility + shader-replace OK' : 'Installed with FULL package'],
      [st.vc_redist_ok, 'VC++ x64 Runtime', st.vc_redist_ok ? 'Installed' : 'Missing (required)'],
      [st.dlss_files.length >= 2, 'NVIDIA DLSS', `${st.dlss_files.length} DLL(s) installed`],
      [st.fsr_files.length >= 2, 'AMD FSR', `${st.fsr_files.length} DLL(s) installed`],
      [st.streamline_files.length >= 5, 'Streamline SDK', `${st.streamline_files.length} DLL(s) installed`],
      [st.mfg_installed, 'MFG Unlocker', st.mfg_installed ? 'mfg\\winmm.dll active' : 'Optional (RTX 30 DLSS-FG)'],
    ];
    $('overview-checklist').innerHTML = checks.map(([ok, title, sub]) => `
      <li class="${ok ? 'ok' : 'warn'}">
        <span class="check-ico">${ok ? SVG_CHECK : SVG_DOT}</span>
        <div class="check-main">
          <span class="check-title">${esc(title)}</span>
          <span class="check-sub">${esc(sub)}</span>
        </div>
      </li>
    `).join('');

    // Launch options controls
    document.querySelectorAll('[data-console]').forEach(b => {
      b.classList.toggle('active', b.dataset.console === (cfg.console_profile || 'series-s'));
    });

    const fr = cfg.frame_rate || '60';
    if (FPS_PRESETS.includes(fr)) {
      $('opt-framerate').value = fr;
      $('opt-fps-custom').classList.add('hidden');
    } else {
      $('opt-framerate').value = 'custom';
      $('opt-fps-custom').value = fr;
      $('opt-fps-custom').classList.remove('hidden');
    }

    const sb = cfg.stream_budget || '3000';
    if (BUDGET_PRESETS.includes(sb)) {
      $('opt-budget-preset').value = sb;
      $('opt-budget-custom').classList.add('hidden');
    } else {
      $('opt-budget-preset').value = 'custom';
      $('opt-budget-custom').value = sb;
      $('opt-budget-custom').classList.remove('hidden');
    }

    $('opt-skip-intro').checked = !!cfg.skip_intro;

    document.querySelectorAll('.env-toggle').forEach(el => {
      const k = el.dataset.key;
      const val = cfg.env_flags ? cfg.env_flags[k] : undefined;
      el.checked = val === el.dataset.on || (el.dataset.on === 'default' && val !== '0');
    });
    document.querySelectorAll('.env-select').forEach(el => {
      const k = el.dataset.key;
      if (cfg.env_flags && cfg.env_flags[k] !== undefined) el.value = cfg.env_flags[k];
    });
    $('opt-extra-env').value = cfg.extra_env || '';

    // Graphics controls
    document.querySelectorAll('.gfx-select').forEach(el => {
      const val = state.graphics[el.dataset.key] || 'default';
      el.value = [...el.options].some(o => o.value === val) ? val : 'default';
    });
    document.querySelectorAll('.gfx-toggle').forEach(el => {
      const val = state.graphics[el.dataset.key] || 'off';
      el.checked = val === el.dataset.on;
    });

    // Components tab (hide Download & Install buttons once detected & installed)
    const dlssOk = renderComponentPill('pill-dlss', 'files-dlss', 'dlss', st.dlss_files, 2);
    const fsrOk = renderComponentPill('pill-fsr', 'files-fsr', 'fsr', st.fsr_files, 2);
    renderComponentPill('pill-streamline', 'files-streamline', 'streamline', st.streamline_files, 5);

    const pMfg = $('pill-mfg');
    pMfg.textContent = st.mfg_installed ? 'Installed' : 'Missing';
    pMfg.className = `pill ${st.mfg_installed ? 'ok' : 'warn'}`;
    $('files-mfg').innerHTML = st.mfg_installed
      ? `<span class="file-chip">winmm.dll</span><span class="file-chip">RTX40MFG-UI.ini</span>`
      : `<span class="file-empty">Not installed — click Download &amp; Install to fetch dashdogy/MFG-Unlocker</span>`;
    const mfgBtn = document.querySelector('[data-install="mfg"]');
    if (mfgBtn) {
      const wrap = mfgBtn.closest('.comp-actions');
      if (wrap) wrap.classList.toggle('hidden', st.mfg_installed);
    }

    const pOpti = $('pill-opti');
    if (pOpti) {
      pOpti.textContent = st.optiscaler_installed ? 'Installed' : 'Optional';
      pOpti.className = `pill ${st.optiscaler_installed ? 'ok' : ''}`;
      const optiFiles = st.optiscaler_files || [];
      $('files-opti').innerHTML = st.optiscaler_installed
        ? optiFiles.map(f => `<span class="file-chip">${esc(f)}</span>`).join('')
        : `<span class="file-empty">Optional — needed only on RTX 20/30 for 2x–6x DLSS/XeFG frame generation (not needed on RTX 40/50 or AMD)</span>`;
      const optiInstallBtn = document.querySelector('[data-install="optiscaler"]');
      const optiRemoveBtn = document.querySelector('[data-remove="optiscaler"]');
      if (optiInstallBtn) optiInstallBtn.classList.toggle('hidden', !!st.optiscaler_installed);
      if (optiRemoveBtn) optiRemoveBtn.classList.toggle('hidden', !st.optiscaler_installed);
    }

    const bundleBtn = document.querySelector('[data-install="dlss_fsr"]');
    if (bundleBtn) bundleBtn.classList.toggle('hidden', dlssOk && fsrOk);

    // Settings & Updates channel & GPU track selectors
    const ch = cfg.release_channel || 'stable';
    const tr = cfg.gpu_track || 'auto';
    $('opt-channel-upd').value = ch;
    $('opt-track-upd').value = tr;
    document.querySelectorAll('[data-channel]').forEach(b => b.classList.toggle('active', b.dataset.channel === ch));
    document.querySelectorAll('[data-track]').forEach(b => b.classList.toggle('active', b.dataset.track === tr));
    $('opt-autocheck').checked = !!cfg.auto_check_updates;

    // Saved Profiles UI (Launch options + Overview quick switcher)
    renderProfiles();
  }

  function formatDuration(secs) {
    const s = Math.max(0, Math.floor(Number(secs) || 0));
    if (s === 0) return '0m';
    if (s < 60) return '< 1m';
    const hrs = Math.floor(s / 3600);
    const mins = Math.floor((s % 3600) / 60);
    if (hrs > 0) return `${hrs}h ${mins}m`;
    return `${mins}m`;
  }

  function renderPlaytime(liveSecs = null) {
    const cfg = state.config;
    if (!cfg) return;
    const total = cfg.total_playtime_secs || 0;
    const last = cfg.last_session_secs || 0;
    const valEl = $('metric-playtime');
    const subEl = $('metric-last-session');
    if (valEl) valEl.textContent = formatDuration(total);
    if (subEl) {
      if (state.running && liveSecs !== null && liveSecs >= 60) {
        subEl.textContent = `(Session: ${formatDuration(liveSecs)})`;
        subEl.classList.remove('hidden');
      } else if (last > 0) {
        subEl.textContent = `(Last: ${formatDuration(last)})`;
        subEl.classList.remove('hidden');
      } else {
        subEl.textContent = '';
        subEl.classList.add('hidden');
      }
    }
  }

  function formatTrackLabel(tr) {
    if (tr === 'amd') return 'AMD';
    if (tr === 'arc' || tr === 'intel') return 'Intel Arc';
    return 'NVIDIA';
  }

  function getResolvedTrack() {
    const cfgTrack = (state.config && state.config.gpu_track) || 'auto';
    if (cfgTrack === 'amd') return 'amd';
    if (cfgTrack === 'arc' || cfgTrack === 'intel') return 'arc';
    if (cfgTrack === 'nvidia') return 'nvidia';
    return (state.hardware && state.hardware.recommended_track) || 'nvidia';
  }

  function renderProfiles() {
    const cfg = state.config;
    if (!cfg) return;
    const list = cfg.profiles || [];
    const active = cfg.active_profile || '';

    const sel = $('sel-profile');
    const ovSel = $('sel-overview-profile');
    const badge = $('badge-active-profile');

    if (active && list.some(p => p.name.toLowerCase() === active.toLowerCase())) {
      badge.textContent = `Active: ${active}`;
      badge.classList.remove('hidden');
    } else {
      badge.classList.add('hidden');
    }

    if (!list.length) {
      sel.innerHTML = `<option value="">No saved profiles</option>`;
      sel.disabled = true;
      $('btn-apply-profile').disabled = true;
      $('btn-update-profile').disabled = true;
      $('btn-delete-profile').disabled = true;
      ovSel.classList.add('hidden');
    } else {
      const prevVal = sel.value;
      sel.disabled = false;
      sel.innerHTML = list.map(p => `<option value="${esc(p.name)}">${esc(p.name)}</option>`).join('');
      if (active && list.some(p => p.name === active)) sel.value = active;
      else if (prevVal && list.some(p => p.name === prevVal)) sel.value = prevVal;

      $('btn-apply-profile').disabled = false;
      $('btn-update-profile').disabled = false;
      $('btn-delete-profile').disabled = false;

      ovSel.classList.remove('hidden');
      const hasActive = active && list.some(p => p.name.toLowerCase() === active.toLowerCase());
      const placeholder = hasActive ? '' : `<option value="" disabled selected>Switch profile…</option>`;
      ovSel.innerHTML =
        placeholder +
        list.map(p => `<option value="${esc(p.name)}" ${p.name.toLowerCase() === active.toLowerCase() ? 'selected' : ''}>Profile: ${esc(p.name)}</option>`).join('');
    }

    renderPlayProfileMenu();
  }

  function closePlayMenu() {
    $('play-profile-menu').classList.add('hidden');
    $('btn-play-menu').classList.remove('open');
    $('btn-play-menu').setAttribute('aria-expanded', 'false');
  }

  function renderPlayProfileMenu() {
    const menu = $('play-profile-menu');
    const cfg = state.config;
    if (!menu || !cfg) return;
    const list = cfg.profiles || [];
    const active = (cfg.active_profile || '').toLowerCase();

    let bodyHtml = '';
    if (!list.length) {
      bodyHtml = `<div class="pm-empty">No saved profiles yet. Save your Main config in <strong>Graphics &rarr; Saved Profiles</strong> to launch directly with any profile.</div>`;
    } else {
      bodyHtml = list.map(p => {
        const isAct = p.name.toLowerCase() === active;
        const profStr = p.console_profile === 'series-x' ? 'Series X' : 'Series S';
        const fpsStr = p.frame_rate === 'default' ? 'Default FPS' : `${p.frame_rate} FPS`;
        const budStr = p.stream_budget === 'default' ? 'Default MB' : `${p.stream_budget} MB`;
        const gfx = p.graphics || {};
        const up = gfx.upscaler && gfx.upscaler !== 'default'
          ? `${gfx.upscaler.toUpperCase()}${gfx.upscaler_mode && gfx.upscaler_mode !== 'default' ? ' ' + gfx.upscaler_mode : ''}`
          : '';
        const meta = [profStr, fpsStr, budStr, up].filter(Boolean).join(' · ');
        return `
          <button class="pm-item" data-launch-profile="${esc(p.name)}" role="menuitem">
            <span class="pm-play-ico">${SVG_PLAY}</span>
            <div class="pm-body">
              <div class="pm-name">
                <span>${esc(p.name)}</span>
                ${isAct ? '<span class="pm-active-dot" title="Active profile"></span>' : ''}
              </div>
              <div class="pm-meta">${esc(meta)}</div>
            </div>
          </button>
        `;
      }).join('');
    }

    menu.innerHTML = `
      <div class="pm-head">Launch with profile</div>
      ${bodyHtml}
      <div class="pm-div"></div>
      <button class="pm-footer" id="btn-pm-manage">
        <span>Manage / Save Profiles</span>
        <span>&rarr;</span>
      </button>
    `;

    menu.querySelectorAll('[data-launch-profile]').forEach(btn => {
      btn.onclick = async () => {
        const name = btn.dataset.launchProfile;
        closePlayMenu();
        if (state.busy || state.running) return;
        try {
          const res = await invoke('apply_profile', { name });
          state.config = res.config;
          state.status = res.status;
          state.graphics = res.graphics || {};
          renderAll();
          await invoke('launch_game');
          state.running = true;
          renderAll();
          toast(`Launching LarpCity with profile '${name}'…`);
        } catch (e) {
          toast(`Launch failed: ${e}`, 'err');
        }
      };
    });

    const manageBtn = $('btn-pm-manage');
    if (manageBtn) {
      manageBtn.onclick = () => {
        closePlayMenu();
        openSettings(false);
        document.querySelector('.tab[data-tab="graphics"]').click();
        setTimeout(() => $('inp-profile-name').focus(), 60);
      };
    }
  }

  function renderComponentPill(pillId, filesId, installKind, list, minOk) {
    const p = $(pillId);
    const ok = list.length >= minOk;
    p.textContent = ok ? `Installed (${list.length})` : list.length > 0 ? `Partial (${list.length})` : 'Missing';
    p.className = `pill ${ok ? 'ok' : 'warn'}`;
    $(filesId).innerHTML = list.length
      ? list.map(f => `<span class="file-chip">${esc(f)}</span>`).join('')
      : `<span class="file-empty">No DLLs found in this folder</span>`;
    const btn = document.querySelector(`[data-install="${installKind}"]`);
    if (btn) {
      const wrap = btn.closest('.comp-actions');
      if (wrap) wrap.classList.toggle('hidden', ok);
    }
    return ok;
  }

  function renderHardware() {
    const hw = state.hardware;
    if (!hw) return;
    $('hw-gpu').textContent = hw.gpu_name;
    $('hw-vram').textContent = hw.vram_gb ? `${hw.vram_gb} GB` : 'Unknown';
    $('hw-ram').textContent = hw.ram_gb ? `${hw.ram_gb} GB` : 'Unknown';
    $('hw-cpu').textContent = `${hw.cpu_name}${hw.cpu_threads ? ` (${hw.cpu_threads}T)` : ''}`;
    $('hw-driver').textContent = hw.driver_version || 'Unknown';
    $('hw-track').textContent = `${formatTrackLabel(hw.recommended_track)} (Auto)`;
    $('hw-heap').textContent = hw.nv_shader_heap || 'Unknown';
    $('pc-rec-note').textContent = hw.recommendation_note || '';
    const autoOpt = $('opt-track-auto-lbl');
    if (autoOpt) {
      autoOpt.textContent = `Auto (Detected: ${formatTrackLabel(hw.recommended_track)})`;
    }

    const heapOk = (hw.nv_shader_heap || '').includes('1024') || (hw.nv_shader_heap || '').includes('2048');
    const pHeap = $('pill-heap');
    pHeap.textContent = hw.nv_shader_heap || 'Unknown';
    pHeap.className = `pill ${heapOk ? 'ok' : 'warn'}`;
    const hDot = $('hw-heap-dot');
    if (hDot) hDot.className = `pc-dot ${heapOk ? 'ok' : 'warn'}`;
  }

  function renderLauncherUpdate() {
    const lu = state.launcherUpdate;
    const ver = (lu && lu.current_version) || state.launcherVersion || 'v1.0.0';
    $('settings-launcher-ver').textContent = `LarpCity Launcher ${ver} · Native Rust + WebView2`;
    $('set-launcher-ver-badge').textContent = ver;

    const tbBtn = $('btn-tb-launcher-update');
    const setBtn = $('btn-self-update');
    const notesBtn = $('btn-launcher-notes');
    const desc = $('set-launcher-upd-desc');

    if (!lu) {
      tbBtn.classList.add('hidden');
      setBtn.classList.add('hidden');
      notesBtn.classList.add('hidden');
      desc.textContent = 'Click "Check now" to check Domox88/LarpCity-Launcher for updates.';
      return;
    }

    if (lu.update_available) {
      $('tb-launcher-update-label').textContent = `Update Launcher ${lu.latest_version}`;
      tbBtn.classList.remove('hidden');
      setBtn.textContent = `Update to ${lu.latest_version} & Restart`;
      setBtn.classList.remove('hidden');
      notesBtn.classList.toggle('hidden', !lu.html_url);
      desc.textContent = `New launcher version ${lu.latest_version} is available on GitHub (installed: ${lu.current_version}).`;
    } else {
      tbBtn.classList.add('hidden');
      setBtn.classList.add('hidden');
      notesBtn.classList.toggle('hidden', !lu.html_url);
      desc.textContent = `Launcher is up to date (${lu.current_version}).`;
    }
  }

  async function doSelfUpdateLauncher() {
    if (state.busy) return;
    state.busy = true;
    $('btn-tb-launcher-update').disabled = true;
    $('btn-self-update').disabled = true;
    openSettings(false);
    toast('Downloading launcher update & restarting…');
    try {
      await invoke('self_update_launcher');
    } catch (e) {
      toast(`Launcher update failed: ${e}`, 'err');
      state.busy = false;
      $('btn-tb-launcher-update').disabled = false;
      $('btn-self-update').disabled = false;
    }
  }

  function renderBuildTools() {
    const t = state.buildTools;
    if (!t) return;

    const setTool = (pillId, dlId, descId, ok, okDesc, missingDesc) => {
      const p = $(pillId);
      p.textContent = ok ? 'Ready' : 'Missing';
      p.className = `pill ${ok ? 'ok' : 'warn'}`;
      $(dlId).classList.toggle('hidden', ok);
      if (ok && okDesc) $(descId).textContent = okDesc;
      else if (!ok && missingDesc) $(descId).innerHTML = missingDesc;
    };

    setTool('tool-git', 'dl-git', 'dev-git-desc', t.git_ok, t.git_version, 'Required to clone <code>larpcity/larp</code> and pull PR branches.');
    setTool('tool-cargo', 'dl-cargo', 'dev-cargo-desc', t.cargo_ok, t.cargo_version, 'Required Rust compiler toolchain (<code>rustup.rs</code>).');
    setTool('tool-msvc', 'dl-msvc', 'dev-msvc-desc', t.msvc_ok, t.msvc_note, 'Install Visual Studio 2022 Build Tools with "Desktop development with C++".');
    setTool('tool-dxc', 'dl-dxc', 'dev-dxc-desc', t.dxc_ok, t.dxc_path, 'DirectX Shader Compiler (<code>dxc.exe</code>) from the Windows 10/11 SDK.');

    const dot = $('dev-summary-dot');
    dot.classList.toggle('ok', t.all_ready);
    $('dev-summary-text').textContent = t.all_ready
      ? 'Git, Rust, MSVC C++ and Windows SDK are ready'
      : 'Some build tools are missing — use the Download buttons below to install them';

    const btn = $('btn-build-source');
    btn.disabled = state.busy || !t.all_ready;
    $('src-note').innerHTML = t.all_ready
      ? `All build tools detected (${t.repo_cloned ? 'repo cached — fast incremental builds' : 'will clone larpcity/larp on first build'}). Live compiler logs stream in the Activity tab.`
      : 'Install the missing developer tools above first, then click Re-check.';
  }

  function renderUpdates() {
    const u = state.updates;
    if (!u) return;

    const heroBadge = $('hero-update-badge');
    const tabPill = $('tab-update-count');
    const heroUpdBtn = $('btn-hero-update');
    const instBtn = $('btn-install-update');
    const statusBox = $('update-status-box');
    const installed = state.status && state.status.larp_exe_exists;

    if (!installed && u.latest_release) {
      heroBadge.textContent = `${u.latest_version} ready`;
      heroBadge.classList.remove('hidden');
      tabPill.classList.add('hidden');
      heroUpdBtn.classList.remove('highlight');
      statusBox.classList.add('has-update');
      $('hero-update-text').textContent = 'Releases';
      $('upd-headline').textContent = `Ready to install LarpCity ${u.latest_version}`;
      const trackLabel = formatTrackLabel(u.gpu_track || 'nvidia');
      $('upd-meta').textContent = `Track: ${trackLabel} · Channel: ${u.channel} · Official FULL Windows ${trackLabel} package with SHA-256 verification.`;
      instBtn.textContent = `Install ${u.latest_version}`;
      instBtn.classList.remove('hidden');
    } else if (u.update_available) {
      heroBadge.textContent = `${u.latest_version} available`;
      heroBadge.classList.remove('hidden');
      tabPill.textContent = u.pending_count;
      tabPill.classList.remove('hidden');
      heroUpdBtn.classList.add('highlight');
      statusBox.classList.add('has-update');
      $('hero-update-text').textContent = `Update → ${u.latest_version}`;
      $('upd-headline').textContent = `Update available: ${u.installed_version} → ${u.latest_version} (${u.pending_count} release${u.pending_count > 1 ? 's' : ''} behind)`;
      const impact = u.latest_release ? u.latest_release.cache_impact : 'UNKNOWN';
      const trackLabel = formatTrackLabel(u.gpu_track || 'nvidia');
      $('upd-meta').textContent = `Track: ${trackLabel} · Channel: ${u.channel} · Shader cache impact: ${impact}${impact === 'FULL' ? ' (one-time recompile on first launch)' : impact === 'NONE' ? ' (reuses existing cache!)' : ''}`;
      instBtn.textContent = `Update to ${u.latest_version}`;
      instBtn.classList.remove('hidden');
    } else if (!u.latest_release) {
      heroBadge.classList.add('hidden');
      tabPill.classList.add('hidden');
      heroUpdBtn.classList.remove('highlight');
      statusBox.classList.remove('has-update');
      $('hero-update-text').textContent = 'No builds';
      const trackLabel = formatTrackLabel(u.gpu_track || 'nvidia');
      $('upd-headline').textContent = `No ${trackLabel} builds found on ${u.channel} channel`;
      $('upd-meta').textContent = u.channel === 'stable'
        ? `Try switching Release Channel to Experimental for ${trackLabel} test builds.`
        : `No matching ${trackLabel} Windows builds were found in recent GitHub releases.`;
      instBtn.classList.add('hidden');
    } else {
      heroBadge.classList.add('hidden');
      tabPill.classList.add('hidden');
      heroUpdBtn.classList.remove('highlight');
      statusBox.classList.remove('has-update');
      $('hero-update-text').textContent = 'Up to date';
      const trackLabel = formatTrackLabel(u.gpu_track || 'nvidia');
      $('upd-headline').textContent = `Up to date on ${trackLabel} / ${u.channel} (${u.installed_version})`;
      $('upd-meta').textContent = `Latest on ${trackLabel} (${u.channel}): ${u.latest_version}`;
      instBtn.classList.add('hidden');
    }

    const browse = $('sel-browse-release');
    browse.innerHTML = (u.all_releases || []).map(r => `<option value="${esc(r.tag)}">${esc(r.tag)}${r.prerelease ? ' (RC/Pre)' : ''}</option>`).join('');

    renderAll();
    renderChangelog();
  }

  function renderChangelog() {
    const u = state.updates;
    const box = $('changelog-box');
    if (!u) {
      box.innerHTML = '<div class="muted">Click "Check GitHub Now" to load changelogs.</div>';
      return;
    }

    let list = [];
    if (state.clMode === 'combined') {
      $('sel-browse-release').classList.add('hidden');
      list = u.pending_releases && u.pending_releases.length ? u.pending_releases : (u.latest_release ? [u.latest_release] : []);
    } else if (state.clMode === 'latest') {
      $('sel-browse-release').classList.add('hidden');
      list = u.latest_release ? [u.latest_release] : [];
    } else {
      $('sel-browse-release').classList.remove('hidden');
      const tag = $('sel-browse-release').value;
      const found = (u.all_releases || []).find(r => r.tag === tag);
      list = found ? [found] : [];
    }

    if (!list.length) {
      box.innerHTML = '<div class="muted">No releases found for this channel.</div>';
      return;
    }

    const headerNote = state.clMode === 'combined' && u.pending_count > 1
      ? `<div class="combined-banner"><strong>Combined Changelog</strong> · Showing all <strong>${u.pending_count} pending releases</strong> (${esc(u.installed_version)} &rarr; ${esc(u.latest_version)})</div>`
      : '';

    box.innerHTML = headerNote + list.map(r => {
      const date = r.published_at ? r.published_at.slice(0, 10) : '';
      const cacheCls = r.cache_impact === 'NONE' ? 'ok' : r.cache_impact === 'FULL' ? 'err' : 'warn';
      return `
        <div class="cl-release">
          <div class="cl-head">
            <span class="cl-tag">${esc(r.tag)}</span>
            <span class="pill ${r.prerelease ? 'warn' : 'ok'}">${r.prerelease ? 'Experimental / RC' : 'Stable'}</span>
            <span class="pill ${cacheCls}">Cache: ${esc(r.cache_impact)}</span>
            <span class="cl-date tabular">${esc(date)}</span>
          </div>
          <div class="cl-body">${renderMarkdown(r.body)}</div>
        </div>
      `;
    }).join('');
  }

  function renderMarkdown(md) {
    if (!md) return '<p class="muted">No notes provided.</p>';
    const lines = md.split(/\r?\n/);
    let html = '';
    let inList = false;
    for (let raw of lines) {
      let line = raw.trim();
      if (!line || line === '---') {
        if (inList) { html += '</ul>'; inList = false; }
        continue;
      }
      if (line.startsWith('|')) continue;
      const inline = (s) => esc(s)
        .replace(/`([^`]+)`/g, '<code>$1</code>')
        .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
        .replace(/\[([^\]]+)\]\((https?:\/\/[^)]+)\)/g, '$1');

      if (line.startsWith('#### ')) { if (inList) { html += '</ul>'; inList = false; } html += `<h4>${inline(line.slice(5))}</h4>`; }
      else if (line.startsWith('### ')) { if (inList) { html += '</ul>'; inList = false; } html += `<h3>${inline(line.slice(4))}</h3>`; }
      else if (line.startsWith('## ')) { if (inList) { html += '</ul>'; inList = false; } html += `<h2>${inline(line.slice(3))}</h2>`; }
      else if (line.startsWith('- ') || line.startsWith('* ')) { if (!inList) { html += '<ul>'; inList = true; } html += `<li>${inline(line.slice(2))}</li>`; }
      else if (line.startsWith('> ')) { if (inList) { html += '</ul>'; inList = false; } html += `<p><em>${inline(line.slice(2))}</em></p>`; }
      else { if (inList) { html += '</ul>'; inList = false; } html += `<p>${inline(line)}</p>`; }
    }
    if (inList) html += '</ul>';
    return html;
  }

  function classifyLog(line) {
    if (line.startsWith('[Launcher]') || line.startsWith('[Updater]') || line.startsWith('[Installer]') || line.startsWith('[NV Profile]') || line.startsWith('[Build]')) return 'sys';
    if (line.includes(' ERROR ') || line.includes('error:')) return 'err';
    if (line.includes(' WARN ') || line.includes('warning:')) return 'warn';
    if (line.includes(' fps, ') || line.includes('card memory,')) return 'fps';
    return 'normal';
  }

  function appendLogLine(line) {
    state.logs.push(line);
    if (state.logs.length > 800) state.logs.shift();
    renderLogs();
  }

  function renderLogs() {
    const term = $('log-terminal');
    const filtered = state.logs.filter(l => {
      if (state.logFilter === 'all') return true;
      const cls = classifyLog(l);
      if (state.logFilter === 'warn') return cls === 'warn' || cls === 'err' || cls === 'sys';
      if (state.logFilter === 'fps') return cls === 'fps' || cls === 'sys';
      return true;
    });
    $('log-count').textContent = `${filtered.length} lines`;
    term.innerHTML = filtered.map(l => `<div class="log-line ${classifyLog(l)}">${esc(l)}</div>`).join('');
    term.scrollTop = term.scrollHeight;
  }

  function esc(s) {
    return String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  }

  function collectConfigFromUi() {
    const cfg = JSON.parse(JSON.stringify(state.config));
    cfg.larp_dir = $('sel-detected-larp').value || cfg.larp_dir;
    cfg.game_dir = $('inp-game-dir').value.trim();

    const activeCon = document.querySelector('[data-console].active');
    if (activeCon) cfg.console_profile = activeCon.dataset.console;

    const frSel = $('opt-framerate').value;
    cfg.frame_rate = frSel === 'custom' ? ($('opt-fps-custom').value || '60') : frSel;

    const bp = $('opt-budget-preset').value;
    cfg.stream_budget = bp === 'custom' ? ($('opt-budget-custom').value || '3000') : bp;

    cfg.skip_intro = $('opt-skip-intro').checked;
    cfg.release_channel = $('opt-channel-upd').value;
    cfg.gpu_track = $('opt-track-upd').value || 'auto';
    cfg.auto_check_updates = $('opt-autocheck').checked;
    cfg.extra_env = $('opt-extra-env').value;
    cfg.env_flags = cfg.env_flags || {};

    document.querySelectorAll('.env-toggle').forEach(el => {
      cfg.env_flags[el.dataset.key] = el.checked ? el.dataset.on : el.dataset.off;
    });
    document.querySelectorAll('.env-select').forEach(el => {
      cfg.env_flags[el.dataset.key] = el.value;
    });
    return cfg;
  }

  async function saveCurrentConfig(silent = true) {
    try {
      const res = await invoke('save_config', collectConfigFromUi());
      state.config = res.config;
      state.status = res.status;
      state.graphics = res.graphics;
      renderAll();
      if (!silent) toast('Saved');
    } catch (e) {
      toast(`Save failed: ${e}`, 'err');
    }
  }

  async function syncGraphicsFromDisk() {
    if (!state.config || state.busy) return;
    try {
      const res = await invoke('read_graphics');
      if (res && res.graphics) {
        const prev = JSON.stringify(state.graphics || {});
        const next = JSON.stringify(res.graphics);
        if (prev !== next) {
          state.graphics = res.graphics;
          renderAll();
        }
      }
    } catch (_) {}
  }

  async function saveGraphicsFromUi(showToast = false) {
    const updates = {};
    document.querySelectorAll('.gfx-select').forEach(el => { updates[el.dataset.key] = el.value; });
    document.querySelectorAll('.gfx-toggle').forEach(el => {
      updates[el.dataset.key] = el.checked ? el.dataset.on : el.dataset.off;
    });
    try {
      const res = await invoke('save_graphics', updates);
      state.graphics = res.graphics;
      renderAll();
      if (showToast) toast('Graphics saved to settings.ini');
    } catch (e) { toast(`Graphics save failed: ${e}`, 'err'); }
  }

  async function doCheckUpdates(silent = false) {
    try {
      $('hero-update-text').textContent = 'Checking…';
      const res = await invoke('check_updates', {
        channel: state.config.release_channel,
        gpu_track: state.config.gpu_track || 'auto',
      });
      state.updates = res;
      renderUpdates();
      if (!silent) {
        const tr = formatTrackLabel(res.gpu_track || 'nvidia');
        toast(res.update_available ? `Update ${res.latest_version} (${tr}) available!` : `Latest on ${tr} (${res.channel}): ${res.latest_version}`);
      }
    } catch (e) {
      $('hero-update-text').textContent = 'Check Updates';
      if (!silent) toast(`Update check failed: ${e}`, 'err');
    }
  }

  async function doInstallOrUpdate(tag = '') {
    if (state.busy) return;
    state.busy = true;
    renderAll();
    $('btn-install-update').disabled = true;
    try {
      const targetTag = tag || (state.updates && state.updates.latest_release ? state.updates.latest_release.tag : '');
      const res = await invoke('install_update', { tag: targetTag });
      state.status = res.status;
      renderAll();
      await doCheckUpdates(true);
      toast(res.message);
    } catch (e) {
      toast(`Install failed: ${e}`, 'err');
    } finally {
      state.busy = false;
      $('btn-install-update').disabled = false;
      renderAll();
    }
  }

  async function pickGameFolder() {
    const res = await invoke('pick_folder', { title: 'Select Game Directory (game_scarlett_master.exe)', start: state.config.game_dir });
    if (res && res.path) {
      $('inp-game-dir').value = res.path;
      await saveCurrentConfig(false);
    }
  }

  async function setChannel(ch) {
    $('opt-channel-upd').value = ch;
    document.querySelectorAll('[data-channel]').forEach(b => b.classList.toggle('active', b.dataset.channel === ch));
    await saveCurrentConfig(true);
    await doCheckUpdates(false);
  }

  async function setGpuTrack(tr) {
    $('opt-track-upd').value = tr;
    document.querySelectorAll('[data-track]').forEach(b => b.classList.toggle('active', b.dataset.track === tr));
    await saveCurrentConfig(true);
    await doCheckUpdates(false);
  }

  function bindEvents() {
    // Titlebar & window controls
    $('btn-min').onclick = () => invoke('win_minimize');
    $('btn-max').onclick = () => invoke('win_maximize');
    $('btn-close').onclick = () => invoke('win_close');
    $('drag-region').addEventListener('mousedown', (e) => {
      if (e.button === 0 && e.detail === 1) invoke('win_drag');
    });
    $('drag-region').addEventListener('dblclick', () => invoke('win_maximize'));

    // Settings page toggles & launcher self-update
    $('btn-toggle-settings').onclick = () => openSettings(!state.settingsOpen);
    $('btn-tb-launcher-update').onclick = () => doSelfUpdateLauncher();
    $('btn-self-update').onclick = () => doSelfUpdateLauncher();
    $('btn-launcher-notes').onclick = () => {
      if (state.launcherUpdate && state.launcherUpdate.html_url) {
        invoke('open_path', { path: state.launcherUpdate.html_url });
      }
    };
    $('btn-check-launcher-upd').onclick = async () => {
      try {
        $('set-launcher-upd-desc').textContent = 'Checking GitHub…';
        const lu = await invoke('check_launcher_update');
        state.launcherUpdate = lu;
        renderLauncherUpdate();
        toast(lu.update_available ? `Launcher ${lu.latest_version} is available!` : `Launcher is up to date (${lu.current_version})`);
      } catch (e) {
        $('set-launcher-upd-desc').textContent = `Check failed: ${e}`;
        toast(`Check failed: ${e}`, 'err');
      }
    };
    $('btn-hero-settings').onclick = () => openSettings(true);
    $('btn-settings-back').onclick = () => openSettings(false);
    $('btn-details-settings').onclick = () => openSettings(true);
    $('btn-setup-open-settings').onclick = () => openSettings(true);

    // Main tabs
    document.querySelectorAll('.tab').forEach(btn => {
      btn.onclick = () => {
        document.querySelectorAll('.tab').forEach(b => b.classList.remove('active'));
        document.querySelectorAll('.tab-pane').forEach(p => p.classList.remove('active'));
        btn.classList.add('active');
        $(`tab-${btn.dataset.tab}`).classList.add('active');
        if (btn.dataset.tab === 'graphics' || btn.dataset.tab === 'overview') {
          syncGraphicsFromDisk();
        }
      };
    });

    // Auto-sync in-game F10 settings.ini changes on window focus & periodically while running
    window.addEventListener('focus', () => syncGraphicsFromDisk());
    setInterval(() => {
      if (state.running) syncGraphicsFromDisk();
    }, 3000);

    // Split Play button profile dropdown
    $('btn-play-menu').onclick = (e) => {
      e.stopPropagation();
      const menu = $('play-profile-menu');
      const isOpen = !menu.classList.contains('hidden');
      if (isOpen) {
        closePlayMenu();
      } else {
        renderPlayProfileMenu();
        menu.classList.remove('hidden');
        $('btn-play-menu').classList.add('open');
        $('btn-play-menu').setAttribute('aria-expanded', 'true');
      }
    };
    document.addEventListener('click', (e) => {
      if (!$('play-split').contains(e.target)) closePlayMenu();
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') closePlayMenu();
    });

    // Dynamic Hero Primary CTA
    $('btn-play').onclick = async () => {
      if (state.busy) return;
      if (state.running) {
        try {
          await invoke('stop_game');
          state.running = false;
          renderAll();
        } catch (e) { toast(String(e), 'err'); }
        return;
      }
      if (!state.status || !state.status.larp_exe_exists) {
        await doInstallOrUpdate();
        return;
      }
      if (!state.status.game_exe_exists) {
        await pickGameFolder();
        return;
      }
      await saveCurrentConfig(true);
      try {
        await invoke('launch_game');
        state.running = true;
        renderAll();
        toast('Launching LarpCity…');
      } catch (e) {
        toast(`Launch failed: ${e}`, 'err');
      }
    };

    $('btn-step-install').onclick = () => doInstallOrUpdate();
    $('btn-step-game').onclick = () => pickGameFolder();
    $('btn-get-vcredist').onclick = () => invoke('open_path', { path: 'https://aka.ms/vs/17/release/vc_redist.x64.exe' });
    $('btn-set-vcredist').onclick = () => invoke('open_path', { path: 'https://aka.ms/vs/17/release/vc_redist.x64.exe' });

    $('btn-hero-update').onclick = async () => {
      if (state.busy) return;
      if (state.updates && state.updates.update_available && state.updates.latest_release) {
        await doInstallOrUpdate();
      } else if (state.updates && !state.status.larp_exe_exists && state.updates.latest_release) {
        await doInstallOrUpdate();
      } else {
        await doCheckUpdates(false);
      }
    };
    $('btn-open-folder').onclick = () => invoke('open_path', { path: state.config.larp_dir });
    $('btn-settings-open-larp').onclick = () => invoke('open_path', { path: state.config.larp_dir });
    $('btn-open-github').onclick = () => invoke('open_path', { path: 'https://git.larpcity.xyz/larpcity/larp/releases' });

    // Settings: Game files & Storage
    $('btn-browse-game').onclick = () => pickGameFolder();
    $('inp-game-dir').onchange = () => saveCurrentConfig(false);
    $('btn-find-game').onclick = async () => {
      const res = await invoke('auto_find_game');
      if (res && res.path) {
        $('inp-game-dir').value = res.path;
        await saveCurrentConfig(false);
        toast(`Found game directory: ${res.path}`);
      } else {
        toast('Could not auto-detect game_scarlett_master.exe — use Choose…', 'err');
      }
    };

    $('sel-detected-larp').onchange = async () => {
      await saveCurrentConfig(false);
      if (state.config.auto_check_updates) doCheckUpdates(true);
    };
    $('btn-browse-larp').onclick = async () => {
      const res = await invoke('pick_folder', { title: 'Select LARP Archive / Install Folder', start: state.config.larp_dir });
      if (res && res.path) {
        const sel = $('sel-detected-larp');
        if (![...sel.options].some(o => o.value === res.path)) sel.add(new Option(res.path, res.path, true, true));
        sel.value = res.path;
        await saveCurrentConfig(false);
      }
    };

    // Launch options auto-save bindings
    document.querySelectorAll('[data-console]').forEach(btn => {
      btn.onclick = () => {
        document.querySelectorAll('[data-console]').forEach(b => b.classList.remove('active'));
        btn.classList.add('active');
        saveCurrentConfig(true);
      };
    });

    $('opt-framerate').onchange = () => {
      const isCustom = $('opt-framerate').value === 'custom';
      $('opt-fps-custom').classList.toggle('hidden', !isCustom);
      if (!isCustom) saveCurrentConfig(true);
    };
    $('opt-fps-custom').onchange = () => saveCurrentConfig(true);

    $('opt-budget-preset').onchange = () => {
      const isCustom = $('opt-budget-preset').value === 'custom';
      $('opt-budget-custom').classList.toggle('hidden', !isCustom);
      if (!isCustom) saveCurrentConfig(true);
    };
    $('opt-budget-custom').onchange = () => saveCurrentConfig(true);

    $('opt-skip-intro').onchange = () => saveCurrentConfig(true);
    $('opt-extra-env').onchange = () => saveCurrentConfig(false);

    document.querySelectorAll('.env-toggle, .env-select').forEach(el => {
      el.addEventListener('change', () => saveCurrentConfig(true));
    });

    // Profiles management
    $('btn-overview-manage-profiles').onclick = () => {
      document.querySelector('.tab[data-tab="graphics"]').click();
      setTimeout(() => $('inp-profile-name').focus(), 60);
    };
    $('sel-overview-profile').onchange = async () => {
      const name = $('sel-overview-profile').value;
      if (!name) return;
      try {
        const res = await invoke('apply_profile', { name });
        state.config = res.config;
        state.status = res.status;
        state.graphics = res.graphics || {};
        renderAll();
        toast(res.message);
      } catch (e) { toast(`Switch failed: ${e}`, 'err'); }
    };
    $('btn-save-profile').onclick = async () => {
      const name = $('inp-profile-name').value.trim();
      if (!name) {
        toast('Enter a profile name first (e.g. Main)', 'err');
        $('inp-profile-name').focus();
        return;
      }
      await saveCurrentConfig(true);
      try {
        const res = await invoke('save_profile', { name });
        state.config = res.config;
        state.status = res.status;
        state.graphics = res.graphics || {};
        $('inp-profile-name').value = '';
        renderAll();
        toast(res.message);
      } catch (e) { toast(`Save profile failed: ${e}`, 'err'); }
    };
    $('inp-profile-name').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') $('btn-save-profile').click();
    });
    $('btn-apply-profile').onclick = async () => {
      const name = $('sel-profile').value;
      if (!name) return;
      try {
        const res = await invoke('apply_profile', { name });
        state.config = res.config;
        state.status = res.status;
        state.graphics = res.graphics || {};
        renderAll();
        toast(res.message);
      } catch (e) { toast(`Apply failed: ${e}`, 'err'); }
    };
    $('btn-update-profile').onclick = async () => {
      const name = $('sel-profile').value;
      if (!name) return;
      await saveCurrentConfig(true);
      try {
        const res = await invoke('save_profile', { name });
        state.config = res.config;
        state.status = res.status;
        state.graphics = res.graphics || {};
        renderAll();
        toast(`Updated profile '${name}' with current settings`);
      } catch (e) { toast(`Update failed: ${e}`, 'err'); }
    };
    $('btn-delete-profile').onclick = async () => {
      const name = $('sel-profile').value;
      if (!name) return;
      try {
        const res = await invoke('delete_profile', { name });
        state.config = res.config;
        renderAll();
        toast(res.message);
      } catch (e) { toast(`Delete failed: ${e}`, 'err'); }
    };
    $('btn-export-profile').onclick = async () => {
      const name = $('sel-profile').value;
      if (!name) { toast('Save a profile first to export it.', 'err'); return; }
      try {
        const res = await invoke('export_profile', { name });
        if (!res.cancelled && res.message) toast(res.message);
      } catch (e) { toast(`Export failed: ${e}`, 'err'); }
    };
    $('btn-import-profile').onclick = async () => {
      try {
        const res = await invoke('import_profile');
        if (!res.cancelled && res.config) {
          state.config = res.config;
          renderAll();
          toast(res.message);
        }
      } catch (e) { toast(`Import failed: ${e}`, 'err'); }
    };

    // Graphics auto-save + presets
    document.querySelectorAll('[data-preset]').forEach(btn => {
      btn.onclick = async () => {
        const preset = GRAPHICS_PRESETS[btn.dataset.preset];
        if (!preset) return;
        document.querySelectorAll('.gfx-select').forEach(el => {
          if (preset[el.dataset.key] !== undefined) el.value = preset[el.dataset.key];
        });
        document.querySelectorAll('.gfx-toggle').forEach(el => {
          if (preset[el.dataset.key] !== undefined) el.checked = preset[el.dataset.key] === el.dataset.on;
        });
        await saveGraphicsFromUi(true);
      };
    });
    document.querySelectorAll('.gfx-select, .gfx-toggle').forEach(el => {
      el.addEventListener('change', () => saveGraphicsFromUi(false));
    });
    $('btn-reset-untested').onclick = async () => {
      try {
        const res = await invoke('reset_untested_graphics');
        state.graphics = res.graphics;
        renderAll();
        toast(`Reset ${res.reset_count} advanced [untested] setting(s)`);
      } catch (e) { toast(`Failed: ${e}`, 'err'); }
    };

    // Components
    document.querySelectorAll('[data-install]').forEach(btn => {
      btn.onclick = async () => {
        if (state.busy) return;
        state.busy = true;
        btn.disabled = true;
        try {
          const res = await invoke('install_component', { kind: btn.dataset.install });
          state.status = res.status;
          if (res.config) state.config = res.config;
          renderAll();
          toast(res.message);
        } catch (e) {
          toast(`Install failed: ${e}`, 'err');
        } finally {
          state.busy = false;
          btn.disabled = false;
        }
      };
    });

    document.querySelectorAll('[data-remove]').forEach(btn => {
      btn.onclick = async () => {
        if (state.busy) return;
        state.busy = true;
        btn.disabled = true;
        try {
          const res = await invoke('remove_component', { kind: btn.dataset.remove });
          state.status = res.status;
          if (res.config) state.config = res.config;
          renderAll();
          toast(res.message);
        } catch (e) {
          toast(`Remove failed: ${e}`, 'err');
        } finally {
          state.busy = false;
          btn.disabled = false;
        }
      };
    });
    $('btn-refresh-components').onclick = async () => {
      const res = await invoke('refresh_status');
      state.status = res.status;
      state.hardware = res.hardware;
      state.buildTools = res.build_tools;
      renderAll();
      renderHardware();
      renderBuildTools();
      toast('Status refreshed');
    };
    $('btn-heap-1024').onclick = () => runNvProfile(1024);
    $('btn-heap-2048').onclick = () => runNvProfile(2048);

    // Channel, GPU Track & Updates
    $('opt-channel-upd').onchange = () => setChannel($('opt-channel-upd').value);
    $('opt-track-upd').onchange = () => setGpuTrack($('opt-track-upd').value);
    document.querySelectorAll('[data-channel]').forEach(btn => {
      btn.onclick = () => setChannel(btn.dataset.channel);
    });
    document.querySelectorAll('[data-track]').forEach(btn => {
      btn.onclick = () => setGpuTrack(btn.dataset.track);
    });
    $('opt-autocheck').onchange = () => saveCurrentConfig(true);
    $('btn-check-updates').onclick = () => doCheckUpdates(false);
    $('btn-install-update').onclick = () => doInstallOrUpdate();

    // Developer tools & downloads
    document.querySelectorAll('[data-openurl]').forEach(btn => {
      btn.onclick = () => invoke('open_path', { path: btn.dataset.openurl });
    });
    $('btn-recheck-tools').onclick = async () => {
      state.buildTools = await invoke('check_build_tools');
      renderBuildTools();
      toast('Developer tools re-checked');
    };
    $('src-mode').onchange = () => {
      const mode = $('src-mode').value;
      const inp = $('src-ref');
      if (mode === 'main') {
        inp.classList.add('hidden');
      } else {
        inp.classList.remove('hidden');
        inp.placeholder = mode === 'pr' ? 'PR # e.g. 2665' : 'Branch / tag';
      }
    };
    $('btn-build-source').onclick = async () => {
      if (state.busy) return;
      const mode = $('src-mode').value;
      const target_ref = mode === 'main' ? 'main' : $('src-ref').value.trim();
      if (mode !== 'main' && !target_ref) {
        toast('Please enter a PR number or branch/tag name.', 'err');
        return;
      }
      const bootstrap_runtime = $('src-bootstrap').checked;
      state.busy = true;
      renderAll();
      renderBuildTools();
      // Jump to Activity tab so user watches live compilation!
      openSettings(false);
      document.querySelector('.tab[data-tab="activity"]').click();
      toast('Building LarpCity from source — watching live logs…');
      try {
        const res = await invoke('build_from_source', { mode, target_ref, bootstrap_runtime });
        state.status = res.status;
        renderAll();
        toast(res.message);
      } catch (e) {
        toast(`Build failed: ${e}`, 'err');
      } finally {
        state.busy = false;
        renderAll();
        renderBuildTools();
      }
    };

    // Changelog modes
    document.querySelectorAll('[data-clmode]').forEach(btn => {
      btn.onclick = () => {
        document.querySelectorAll('[data-clmode]').forEach(b => b.classList.remove('active'));
        btn.classList.add('active');
        state.clMode = btn.dataset.clmode;
        renderChangelog();
      };
    });
    $('sel-browse-release').onchange = () => renderChangelog();

    // Activity logs
    document.querySelectorAll('[data-logfilter]').forEach(btn => {
      btn.onclick = () => {
        document.querySelectorAll('[data-logfilter]').forEach(b => b.classList.remove('active'));
        btn.classList.add('active');
        state.logFilter = btn.dataset.logfilter;
        renderLogs();
      };
    });
    $('btn-refresh-log').onclick = async () => {
      const res = await invoke('read_log');
      state.logs = res.logs || [];
      renderLogs();
      toast('Reloaded play.log');
    };
    $('btn-open-log').onclick = () => invoke('open_path', { path: `${state.config.larp_dir}\\logs\\play.log` });
    $('btn-clear-log').onclick = () => { state.logs = []; renderLogs(); };
  }

  async function runNvProfile(mb) {
    try {
      const res = await invoke('apply_nv_profile', { mb });
      state.hardware = res.hardware;
      renderHardware();
      toast(res.message);
    } catch (e) {
      toast(`NV Profile error: ${e}`, 'err');
    }
  }

  async function init() {
    buildDynamicForms();
    bindEvents();
    try {
      const res = await invoke('init_state');
      if (res.launcher_version) state.launcherVersion = res.launcher_version;
      state.config = res.config;
      state.status = res.status;
      state.graphics = res.graphics || {};
      state.logs = res.logs || [];
      state.running = !!res.running;
      renderAll();
      renderLauncherUpdate();
      renderLogs();
      if (state.config.auto_check_updates) {
        doCheckUpdates(true);
      }
    } catch (e) {
      toast(`Init error: ${e}`, 'err');
    }
  }

  document.addEventListener('DOMContentLoaded', init);
})();
