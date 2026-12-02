(() => {
  const $ = (id) => document.getElementById(id);
  const ui = {
    connect: $("connectButton"), form: $("searchForm"), input: $("searchInput"),
    search: $("searchButton"), status: $("status"), heading: $("resultsHeading"),
    count: $("resultCount"), results: $("results"), empty: $("emptyState"),
    player: $("player"), cover: $("playerCover"), title: $("playerTitle"),
    artist: $("playerArtist"), spotifyLink: $("spotifyLink"), toggle: $("toggleButton"),
    previous: $("previousButton"), next: $("nextButton"), progress: $("progress"),
    currentTime: $("currentTime"), duration: $("duration")
  };

  let player = null;
  let sdkReady = false;
  let deviceId = null;
  let currentDuration = 0;
  let currentPosition = 0;
  let paused = true;
  let seeking = false;

  function setStatus(message, kind = "") {
    ui.status.textContent = message;
    ui.status.className = "notice" + (kind ? " " + kind : "");
  }

  function bridge() { return window.AndroidBridge; }

  function accessToken() {
    if (!bridge()) throw new Error("Ta wersja odtwarzacza wymaga aplikacji BigP Player.");
    const token = bridge().getAccessToken();
    if (!token) throw new Error("Polacz konto Spotify ponownie.");
    return token;
  }

  async function spotifyFetch(path, options = {}) {
    const response = await fetch("https://api.spotify.com/v1" + path, {
      ...options,
      headers: {
        Authorization: "Bearer " + accessToken(),
        ...(options.body ? { "Content-Type": "application/json" } : {}),
        ...(options.headers || {})
      }
    });
    if (response.status === 204) return null;
    const text = await response.text();
    let data = {};
    try { data = text ? JSON.parse(text) : {}; } catch (_) { }
    if (!response.ok) {
      const message = data.error?.message || data.error_description || `Spotify API: HTTP ${response.status}`;
      throw new Error(message);
    }
    return data;
  }

  function initPlayer() {
    if (!sdkReady || player || !bridge() || !bridge().hasStreamingScopes()) return;
    try {
      player = new Spotify.Player({
        name: "BigP Player",
        volume: 0.8,
        enableMediaSession: true,
        getOAuthToken: callback => {
          try { callback(accessToken()); }
          catch (error) { setStatus(error.message, "error"); }
        }
      });

      player.addListener("ready", ({ device_id }) => {
        deviceId = device_id;
        ui.connect.textContent = "Polaczono";
        setStatus("Odtwarzacz gotowy. Wybierz utwor, aby zaczac sluchac.", "success");
      });
      player.addListener("not_ready", () => {
        deviceId = null;
        setStatus("Odtwarzacz stracil polaczenie. Sprawdz internet i sprobuj ponownie.", "error");
      });
      player.addListener("player_state_changed", state => {
        if (!state) return;
        paused = state.paused;
        currentPosition = state.position || 0;
        currentDuration = state.duration || 0;
        const track = state.track_window.current_track;
        if (track) {
          ui.title.textContent = track.name || "Nieznany utwor";
          ui.artist.textContent = (track.artists || []).map(item => item.name).join(", ");
          const image = track.album?.images?.[0]?.url || "";
          if (image) ui.cover.src = image;
          ui.spotifyLink.href = track.uri
            ? "https://open.spotify.com/track/" + encodeURIComponent(track.uri.split(":").pop())
            : "https://open.spotify.com";
          ui.player.hidden = false;
        }
        ui.toggle.textContent = paused ? "\u25b6" : "\u275a\u275a";
        ui.toggle.setAttribute("aria-label", paused ? "Odtwarzaj" : "Pauza");
        ui.duration.textContent = formatTime(currentDuration);
        updateProgress();
      });
      player.addListener("initialization_error", ({ message }) => setStatus("Web Playback SDK: " + message, "error"));
      player.addListener("authentication_error", ({ message }) => setStatus("Blad autoryzacji: " + message, "error"));
      player.addListener("account_error", () => setStatus("Pelny streaming wymaga Spotify Premium.", "error"));
      player.addListener("playback_error", ({ message }) => setStatus("Nie udalo sie odtworzyc utworu: " + message, "error"));
      player.addListener("autoplay_failed", () => setStatus("Dotknij przycisku odtwarzania, aby wlaczyc dzwiek.", "error"));
      player.connect().then(connected => {
        if (!connected) setStatus("Nie udalo sie uruchomic odtwarzacza. Sprawdz polaczenie.", "error");
      });
    } catch (error) {
      setStatus("Nie udalo sie uruchomic odtwarzacza: " + error.message, "error");
    }
  }

  function formatTime(milliseconds) {
    const seconds = Math.max(0, Math.floor(milliseconds / 1000));
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }

  function updateProgress() {
    if (!seeking && currentDuration > 0) {
      ui.progress.value = String(Math.min(1000, Math.round(currentPosition * 1000 / currentDuration)));
    }
    ui.currentTime.textContent = formatTime(currentPosition);
  }

  async function searchTracks(query) {
    if (!query.trim()) { ui.input.focus(); return; }
    ui.search.disabled = true;
    ui.search.textContent = "Szukam...";
    ui.results.replaceChildren();
    ui.count.textContent = "";
    ui.empty.hidden = true;
    ui.heading.textContent = `Wyniki dla \"${query.trim()}\"`;
    setStatus("Szukam w katalogu Spotify...");
    try {
      const encoded = encodeURIComponent(query.trim());
      const data = await spotifyFetch(`/search?q=${encoded}&type=track&limit=10&market=PL`);
      const tracks = data.tracks?.items || [];
      ui.count.textContent = tracks.length ? `${tracks.length} utworow` : "";
      ui.empty.hidden = tracks.length > 0;
      if (!tracks.length) {
        ui.empty.querySelector("p").textContent = "Nic nie znaleziono. Sprobuj innego hasla.";
        setStatus("Brak wynikow.");
        return;
      }
      ui.empty.querySelector("p").textContent = "Wpisz nazwe utworu albo wykonawcy.";
      setStatus("Wybierz utwor. Odtwarzanie odbywa sie w BigP Player.", "success");
      tracks.forEach(track => ui.results.appendChild(makeTrackRow(track)));
    } catch (error) {
      ui.empty.hidden = false;
      ui.empty.querySelector("p").textContent = error.message;
      setStatus(error.message, "error");
    } finally {
      ui.search.disabled = false;
      ui.search.textContent = "Szukaj";
    }
  }

  function makeTrackRow(track) {
    const row = document.createElement("article");
    row.className = "track-row";
    const cover = document.createElement("img");
    cover.className = "cover";
    cover.alt = "Okładka albumu";
    cover.loading = "lazy";
    cover.src = track.album?.images?.[2]?.url || track.album?.images?.[0]?.url || "";
    const details = document.createElement("div");
    details.className = "track-details";
    const name = document.createElement("div");
    name.className = "track-name";
    name.textContent = track.name;
    const meta = document.createElement("div");
    meta.className = "track-meta";
    meta.textContent = `${(track.artists || []).map(artist => artist.name).join(", ")} · ${track.album?.name || ""}`;
    details.append(name, meta);
    const external = document.createElement("a");
    external.className = "track-open";
    external.href = track.external_urls?.spotify || "https://open.spotify.com";
    external.target = "_blank";
    external.rel = "noreferrer";
    external.textContent = "Spotify ↗";
    external.addEventListener("click", event => event.stopPropagation());
    const playButton = document.createElement("button");
    playButton.className = "track-play";
    playButton.type = "button";
    playButton.setAttribute("aria-label", `Odtwórz ${track.name}`);
    playButton.textContent = "\u25b6";
    playButton.addEventListener("click", event => { event.stopPropagation(); startTrack(track); });
    row.append(cover, details, external, playButton);
    row.addEventListener("click", () => startTrack(track));
    return row;
  }

  async function startTrack(track) {
    if (!player || !deviceId) {
      setStatus("Player jeszcze sie uruchamia. Sprobuj za chwile.", "error");
      return;
    }
    try {
      await player.activateElement();
      await spotifyFetch(`/me/player/play?device_id=${encodeURIComponent(deviceId)}`, {
        method: "PUT",
        body: JSON.stringify({ uris: [track.uri] })
      });
      currentPosition = 0;
      currentDuration = track.duration_ms || 0;
      ui.player.hidden = false;
      ui.title.textContent = track.name;
      ui.artist.textContent = (track.artists || []).map(artist => artist.name).join(", ");
      ui.cover.src = track.album?.images?.[0]?.url || "";
      ui.spotifyLink.href = track.external_urls?.spotify || "https://open.spotify.com";
      setStatus("Odtwarzam w BigP Player.", "success");
    } catch (error) {
      const extra = /premium/i.test(error.message) ? "" : " Sprawdz konto i zgody Spotify.";
      setStatus(error.message + extra, "error");
    }
  }

  function handleConnect() {
    if (!bridge()) { setStatus("Nie znaleziono mostka aplikacji Android.", "error"); return; }
    if (bridge().hasStreamingScopes()) {
      initPlayer();
      if (!player) setStatus("Lacze odtwarzacz...");
      return;
    }
    bridge().login();
    setStatus("Zaloguj sie i zaakceptuj dostep do streamingu.");
  }

  function showError(message) { setStatus(message, "error"); }
  function onTokenReceived() {
    ui.connect.textContent = "Laczenie...";
    setStatus("Uruchamiam odtwarzacz...");
    initPlayer();
  }

  window.BigPPlayer = { onTokenReceived, showError };
  window.onSpotifyWebPlaybackSDKReady = () => {
    sdkReady = true;
    if (bridge() && bridge().hasStreamingScopes()) initPlayer();
  };

  const sdkScript = document.createElement("script");
  sdkScript.src = "https://sdk.scdn.co/spotify-player.js";
  sdkScript.onerror = () => setStatus("Nie udalo sie pobrac Spotify Web Playback SDK. Sprawdz internet.", "error");
  document.head.appendChild(sdkScript);

  ui.connect.addEventListener("click", handleConnect);
  ui.form.addEventListener("submit", event => { event.preventDefault(); searchTracks(ui.input.value); });
  ui.toggle.addEventListener("click", async () => {
    if (!player) return;
    try { await player.activateElement(); await player.togglePlay(); }
    catch (error) { setStatus(error.message, "error"); }
  });
  ui.previous.addEventListener("click", () => player?.previousTrack());
  ui.next.addEventListener("click", () => player?.nextTrack());
  ui.progress.addEventListener("input", () => {
    seeking = true;
    ui.currentTime.textContent = formatTime(currentDuration * Number(ui.progress.value) / 1000);
  });
  ui.progress.addEventListener("change", async () => {
    const position = currentDuration * Number(ui.progress.value) / 1000;
    seeking = false;
    if (player && currentDuration) {
      try { await player.seek(position); currentPosition = position; }
      catch (error) { setStatus(error.message, "error"); }
    }
  });
  setInterval(() => {
    if (player && !paused && !seeking) {
      currentPosition = Math.min(currentDuration, currentPosition + 1000);
      updateProgress();
    }
  }, 1000);

  if (bridge() && bridge().hasRefreshToken()) {
    if (bridge().hasStreamingScopes()) {
      ui.connect.textContent = "Laczenie ze Spotify...";
      setStatus("Lacze odtwarzacz...");
    } else {
      setStatus("Kliknij Polacz ze Spotify i zaakceptuj dostep do streamingu.");
    }
  }
})();
