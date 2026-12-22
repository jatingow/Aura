import { useState, useEffect, useRef, useCallback, useMemo, lazy, Suspense } from "react";
import {
  Track,
  BaseTheme,
  AccentColor,
  AccentMode,
  UserProfile
} from "./types";
import { ipc, formatIpcError } from "./services/ipc";
import { preferencesStorage } from "./services/persistence";
import { useLibrary } from "./hooks/useLibrary";
import { usePlayback } from "./hooks/usePlayback";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { useArtworkColor } from "./hooks/useArtworkColor";
import { resolveArtworkTheme } from "./services/artworkTheme";
import TitleBar from "./components/TitleBar";
import Sidebar from "./components/Sidebar";
import Library from "./components/Library";
import MainContent from "./components/MainContent";
import PlayerDock from "./components/PlayerDock";
import TopArtistsPanel from "./components/TopArtistsPanel";
import ContextMenu from "./components/ContextMenu";

const Settings = lazy(() => import("./components/Settings"));
const GenresView = lazy(() => import("./components/GenresView"));
const ArtistsView = lazy(() => import("./components/ArtistsView"));
const AlbumsView = lazy(() => import("./components/AlbumsView"));
const AnalyticsView = lazy(() => import("./components/AnalyticsView"));
const ProfileModal = lazy(() => import("./components/ProfileModal"));
const FullScreenPlayer = lazy(() => import("./components/FullScreenPlayer"));
const PlaylistsView = lazy(() => import("./components/PlaylistsView"));

export default function App() {
  preferencesStorage.initializeVersion();

  const [activeTab, setActiveTab] = useState(() => preferencesStorage.getActiveTab());
  const [baseTheme, setBaseTheme] = useState<BaseTheme>(() => preferencesStorage.getBaseTheme());
  const [accentColor, setAccentColor] = useState<AccentColor>(() => preferencesStorage.getAccentColor());
  const [accentMode, setAccentMode] = useState<AccentMode>(() => preferencesStorage.getAccentMode());
  const [fadeDuration, setFadeDuration] = useState<number>(() => preferencesStorage.getFadeDuration());
  const [profile, setProfile] = useState<UserProfile>(() => preferencesStorage.getUserProfile());

  const [showProfileModal, setShowProfileModal] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [notification, setNotification] = useState<string | null>(null);
  const [showLyrics, setShowLyrics] = useState(false);
  const [browsedArtwork, setBrowsedArtwork] = useState<string | null>(null);
  const [isFullScreenPlayer, setIsFullScreenPlayer] = useState(false);

  const isFullScreenPlayerRef = useRef(isFullScreenPlayer);
  isFullScreenPlayerRef.current = isFullScreenPlayer;

  const [menuState, setMenuState] = useState<{
    visible: boolean;
    x: number;
    y: number;
    track: Track | null;
  }>({ visible: false, x: 0, y: 0, track: null });

  useEffect(() => {
    const applyDbPreferences = () => {
      setActiveTab(preferencesStorage.getActiveTab());
      setBaseTheme(preferencesStorage.getBaseTheme());
      setAccentColor(preferencesStorage.getAccentColor());
      setAccentMode(preferencesStorage.getAccentMode());
      setFadeDuration(preferencesStorage.getFadeDuration());
      setProfile(preferencesStorage.getUserProfile());
    };
    window.addEventListener("aura-preferences-ready", applyDbPreferences);
    return () => window.removeEventListener("aura-preferences-ready", applyDbPreferences);
  }, []);

  // Preference persistence
  useEffect(() => { preferencesStorage.setActiveTab(activeTab); }, [activeTab]);
  useEffect(() => { preferencesStorage.setBaseTheme(baseTheme); }, [baseTheme]);
  useEffect(() => { preferencesStorage.setAccentColor(accentColor.id); }, [accentColor.id]);
  useEffect(() => { preferencesStorage.setAccentMode(accentMode); }, [accentMode]);
  useEffect(() => { preferencesStorage.setFadeDuration(fadeDuration); }, [fadeDuration]);
  useEffect(() => { preferencesStorage.setUserProfile(profile); }, [profile]);

  const notify = useCallback((msg: string) => {
    setNotification(msg);
    window.setTimeout(() => setNotification(curr => curr === msg ? null : curr), 4000);
  }, []);

  const library = useLibrary(notify);

  const playback = usePlayback({
    tracksRef: library.tracksRef,
    fadeDuration,
    recordTrackPlay: library.recordTrackPlay,
    notify
  });

  useKeyboardShortcuts({
    togglePause: playback.togglePause,
    playNext: playback.playNext,
    playPrev: playback.playPrev,
    handleSeek: playback.handleSeek,
    isFullScreenPlayerRef,
    setIsFullScreenPlayer,
    progressRef: playback.progressRef,
    currentTrackRef: playback.currentTrackRef
  });

  const artSource = !isFullScreenPlayer && activeTab === "albums" && browsedArtwork ? browsedArtwork : playback.albumArt;
  const artworkColor = useArtworkColor(artSource);
  const { surface: activeBase, accent, immersiveAccent, wash } = useMemo(
    () => resolveArtworkTheme(baseTheme, accentMode, accentColor, artworkColor),
    [baseTheme, accentMode, accentColor, artworkColor]
  );
  const artworkPreview = useMemo(() => {
    const preview = resolveArtworkTheme(baseTheme, "artwork", accentColor, artworkColor);
    return [preview.accent.primary, preview.surface.nowPlayingBg, preview.surface.background];
  }, [baseTheme, accentColor, artworkColor]);
  const isCurrentFavorite = playback.currentTrack
    ? library.favorites.includes(playback.currentTrack.path)
    : false;

  const handleContextMenu = (e: React.MouseEvent, track: Track) => {
    e.preventDefault();
    setMenuState({ visible: true, x: e.clientX, y: e.clientY, track });
  };

  const handleShowInExplorer = async () => {
    if (!playback.currentTrack) return;
    try {
      await ipc.showInExplorer(playback.currentTrack.id ?? null, playback.currentTrack.path);
    } catch (e) {
      console.error("Show in explorer failed:", e);
      notify(`Could not open file location: ${formatIpcError(e)}`);
    }
  };

  return (
    <div className={`aura-shell theme-${baseTheme}`} style={{
      display: "flex",
      flexDirection: "column",
      height: "100vh",
      width: "100vw",
      overflow: "hidden",
      backgroundColor: "var(--bg)",
      color: "var(--text-dark)",
      fontFamily: "-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif"
    }}>
      {/* Tonal surface and control colors derive from artwork by default. */}
      <style>{`
        :root {
          color-scheme: ${baseTheme === "light" ? "light" : "dark"};
          --bg: ${activeBase.background};
          --surface: ${activeBase.surface};
          --surface-solid: ${activeBase.surfaceSolid};
          --surface-hover: ${activeBase.surfaceHover};
          --card-bg: ${activeBase.cardBg};
          --sidebar: ${activeBase.sidebar};
          --primary: ${accent.primary};
          --primary-hover: ${accent.hover};
          --primary-soft: ${accent.soft};
          --primary-ink: ${accent.onPrimary};
          --accent-primary: ${accent.primary};
          --bg-subtle: ${activeBase.surfaceHover};
          --text-dark: ${activeBase.textDark};
          --text-muted: ${activeBase.textMuted};
          --border: ${activeBase.border};
          --border-color: ${activeBase.border};
          --slider-track: ${activeBase.sliderTrack};
          --scrollbar: ${activeBase.scrollbar};
          --scrollbar-hover: ${activeBase.scrollbarHover};
          --now-playing-bg: ${activeBase.nowPlayingBg};
          --heroGradient: ${activeBase.heroGradient};
          --artwork-wash: ${wash};
          --player-ink: ${accent.primary};
          --player-play-bg: ${accent.primary};
          --player-play-ink: ${accent.onPrimary};
          --primary-glow: transparent;
        }
        .aura-fullscreen-player {
          color-scheme: dark;
          --select-bg: #1d2027;
          --select-text: #f4f4f6;
          --primary: ${immersiveAccent.primary};
          --primary-hover: ${immersiveAccent.hover};
          --primary-soft: ${immersiveAccent.soft};
          --primary-ink: ${immersiveAccent.onPrimary};
          --accent-primary: ${immersiveAccent.primary};
          --player-ink: ${immersiveAccent.primary};
          --player-play-bg: ${immersiveAccent.primary};
          --player-play-ink: ${immersiveAccent.onPrimary};
        }
      `}</style>

      {/* 0. CUSTOM TITLEBAR */}
      <TitleBar />

      {/* TOP REGION: SIDEBAR + MAIN VIEWS */}
      <div style={{
        display: "flex",
        flex: 1,
        overflow: "hidden"
      }}>
        {/* 1. SIDEBAR MENU */}
        <Sidebar
          activeTab={activeTab}
          setActiveTab={setActiveTab}
          sleepTimerRemaining={playback.sleepTimerRemaining}
          sleepTimerTracksRemaining={playback.sleepTimerTracksRemaining}
          onOpenSleepTimer={() => {
            if (playback.sleepTimerRemaining !== null || playback.sleepTimerTracksRemaining !== null) {
              playback.setSleepTimer(null);
              playback.setSleepTimerTracks(null);
            } else {
              playback.setSleepTimer(30);
            }
          }}
          profile={profile}
          onOpenProfile={() => setShowProfileModal(true)}
        />

        {/* 2. MAIN CENTER & RIGHT VIEWS */}
        <div className="aura-workspace">
          <Suspense fallback={<main className="glass-panel" style={{ flex: 1, borderRadius: "24px" }} />}>
            {activeTab === "settings" ? (
            <Settings
              scanPath={library.scanPath}
              setScanPath={library.setScanPath}
              musicFolders={library.musicFolders}
              onAddFolder={library.addMusicFolder}
              onRemoveFolder={library.removeMusicFolder}
              onCancelScan={library.cancelScan}
              scanProgress={library.scanProgress}
              onRefreshLibrary={library.refreshFromDb}
              isScanning={library.isScanning}
              handleScan={library.handleScan}
              baseTheme={baseTheme}
              setBaseTheme={setBaseTheme}
              accentColor={accentColor}
              setAccentColor={setAccentColor}
              accentMode={accentMode}
              setAccentMode={setAccentMode}
              artworkPreview={artworkPreview}
              fadeDuration={fadeDuration}
              setFadeDuration={setFadeDuration}
              tracks={library.tracks}
              onClearHistory={library.clearHistory}
              onRefreshDspConfig={playback.refreshDspConfig}
              notify={notify}
            />
          ) : activeTab === "playlists" ? (
            <PlaylistsView
              playlists={library.playlists}
              onRefreshPlaylists={library.refreshFromDb}
              currentTrack={playback.currentTrack}
              isPlaying={playback.isPlaying}
              handlePlayTrack={playback.handlePlayTrack}
              togglePause={playback.togglePause}
              addToQueue={playback.addToQueue}
              notify={notify}
            />
          ) : activeTab === "analytics" ? (
            <AnalyticsView
              tracks={library.tracks}
              handlePlayTrack={playback.handlePlayTrack}
            />
          ) : activeTab === "genres" ? (
            <GenresView
              tracks={library.tracks}
              currentTrack={playback.currentTrack}
              isPlaying={playback.isPlaying}
              handlePlayTrack={playback.handlePlayTrack}
              togglePause={playback.togglePause}
              toggleFavorite={library.toggleFavorite}
              favorites={library.favorites}
            />
          ) : activeTab === "artists" ? (
            <ArtistsView
              tracks={library.tracks}
              handlePlayTrack={playback.handlePlayTrack}
            />
          ) : activeTab === "albums" ? (
            <AlbumsView
              tracks={library.tracks}
              currentTrack={playback.currentTrack}
              isPlaying={playback.isPlaying}
              handlePlayTrack={playback.handlePlayTrack}
              handleContextMenu={handleContextMenu}
              addToQueue={playback.addToQueue}
              setShuffle={playback.setShuffle}
              onAlbumArtworkChange={setBrowsedArtwork}
              onMetadataSaved={updated => {
                library.applyEditedTrack(updated);
                playback.applyEditedTrack(updated);
                notify("Track metadata saved.");
                void library.refreshFromDb();
              }}
            />
          ) : activeTab === "library" ? (
            <Library
              tracks={library.tracks}
              currentTrack={playback.currentTrack}
              isPlaying={playback.isPlaying}
              handlePlayTrack={playback.handlePlayTrack}
              togglePause={playback.togglePause}
              handleContextMenu={handleContextMenu}
              searchQuery={searchQuery}
              setSearchQuery={setSearchQuery}
              favorites={library.favorites}
              toggleFavorite={library.toggleFavorite}
              filterOnlyFavorites={false}
            />
          ) : activeTab === "favorites" ? (
            <Library
              tracks={library.tracks}
              currentTrack={playback.currentTrack}
              isPlaying={playback.isPlaying}
              handlePlayTrack={playback.handlePlayTrack}
              togglePause={playback.togglePause}
              handleContextMenu={handleContextMenu}
              searchQuery={searchQuery}
              setSearchQuery={setSearchQuery}
              favorites={library.favorites}
              toggleFavorite={library.toggleFavorite}
              filterOnlyFavorites={true}
            />
          ) : (
            <MainContent
              tracks={library.tracks}
              currentTrack={playback.currentTrack}
              currentAlbumArt={playback.albumArt}
              isPlaying={playback.isPlaying}
              handlePlayTrack={playback.handlePlayTrack}
              togglePause={playback.togglePause}
              handleContextMenu={handleContextMenu}
              searchQuery={searchQuery}
              setSearchQuery={setSearchQuery}
              favorites={library.favorites}
              toggleFavorite={library.toggleFavorite}
              onSyncLibrary={library.handleScan}
              isScanning={library.isScanning}
              onOpenSettings={() => setActiveTab("settings")}
            />
          )}
          </Suspense>

          {/* RIGHT PANEL: NOW PLAYING COVER ART & TRENDING ARTISTS (or LYRICS) */}
          {(activeTab === "home" || showLyrics) && (
            <TopArtistsPanel
              tracks={library.tracks}
              currentTrack={playback.currentTrack}
              currentAlbumArt={playback.albumArt}
              handlePlayTrack={playback.handlePlayTrack}
              queue={playback.queue}
              removeFromQueue={playback.removeFromQueue}
              showLyrics={showLyrics}
              setShowLyrics={setShowLyrics}
              progress={playback.progress}
              isPlaying={playback.isPlaying}
              handleSeek={playback.handleSeek}
              notify={notify}
              onOpenFullScreen={() => {
                setIsFullScreenPlayer(true);
                void ipc.toggleFullscreen();
              }}
            />
          )}

          {/* 3. FLOATING PLAYER — anchored to the main workspace, not a separate row. */}
          <PlayerDock
            currentTrack={playback.currentTrack}
            albumArt={playback.albumArt}
            isPlaying={playback.isPlaying}
            progress={playback.progress}
            togglePause={playback.togglePause}
            playNext={playback.playNext}
            playPrev={playback.playPrev}
            handleSeek={playback.handleSeek}
            volume={playback.volume}
            handleVolumeChange={playback.handleVolumeChange}
            toggleMute={playback.toggleMute}
            shuffle={playback.shuffle}
            setShuffle={playback.setShuffle}
            repeat={playback.repeat}
            setRepeat={playback.setRepeat}
            queue={playback.queue}
            removeFromQueue={playback.removeFromQueue}
            moveInQueue={playback.moveInQueue}
            clearQueue={playback.clearQueue}
            playQueuedTrack={playback.playQueuedTrack}
            isFavorite={isCurrentFavorite}
            toggleFavorite={() => playback.currentTrack && library.toggleFavorite(playback.currentTrack.path)}
            handleShowInExplorer={handleShowInExplorer}
            onOpenPlaybackSettings={() => setActiveTab("settings")}
            sleepTimerRemaining={playback.sleepTimerRemaining}
            sleepTimerTracksRemaining={playback.sleepTimerTracksRemaining}
            setSleepTimer={playback.setSleepTimer}
            setSleepTimerTracks={playback.setSleepTimerTracks}
            showLyrics={showLyrics}
            toggleLyrics={() => setShowLyrics(prev => !prev)}
            isFullScreen={isFullScreenPlayer}
            toggleFullScreen={() => {
              setIsFullScreenPlayer(prev => {
                const next = !prev;
                void ipc.toggleFullscreen();
                return next;
              });
            }}
          />
        </div>
      </div>

      {/* 4. FULL SCREEN IMMERSIVE PLAYER */}
      {isFullScreenPlayer && (
        <Suspense fallback={null}>
          <FullScreenPlayer
            currentTrack={playback.currentTrack}
            albumArt={playback.albumArt}
            isPlaying={playback.isPlaying}
            progress={playback.progress}
            togglePause={playback.togglePause}
            playNext={playback.playNext}
            playPrev={playback.playPrev}
            handleSeek={playback.handleSeek}
            volume={playback.volume}
            handleVolumeChange={playback.handleVolumeChange}
            toggleMute={playback.toggleMute}
            shuffle={playback.shuffle}
            setShuffle={playback.setShuffle}
            repeat={playback.repeat}
            setRepeat={playback.setRepeat}
            isFavorite={isCurrentFavorite}
            toggleFavorite={() => playback.currentTrack && library.toggleFavorite(playback.currentTrack.path)}
            onClose={() => {
              setIsFullScreenPlayer(false);
              void ipc.toggleFullscreen();
            }}
            notify={notify}
            queue={playback.queue}
            removeFromQueue={playback.removeFromQueue}
            moveInQueue={playback.moveInQueue}
            clearQueue={playback.clearQueue}
            playQueuedTrack={playback.playQueuedTrack}
          />
        </Suspense>
      )}

      {/* USER PROFILE MODAL */}
      {showProfileModal && (
        <Suspense fallback={null}>
          <ProfileModal
            profile={profile}
            onSaveProfile={updated => {
              setProfile(updated);
              notify("Profile updated successfully!");
            }}
            onClose={() => setShowProfileModal(false)}
            tracks={library.tracks}
          />
        </Suspense>
      )}

      {/* CONTEXT MENU */}
      {menuState.visible && menuState.track && (
        <ContextMenu
          x={menuState.x}
          y={menuState.y}
          track={menuState.track}
          closeMenu={() => setMenuState(prev => ({ ...prev, visible: false }))}
          handlePlayTrack={playback.handlePlayTrack}
          insertNext={playback.insertNext}
          addToQueue={playback.addToQueue}
          isFavorite={library.favorites.includes(menuState.track.path)}
          toggleFavorite={library.toggleFavorite}
          playlists={library.playlists}
          onAddToPlaylist={(playlistId, track) => {
            if (!track.id) {
              notify("Track must be scanned into the library first.");
              return;
            }
            void ipc
              .addTrackToPlaylist(playlistId, track.id)
              .then(() => {
                void library.refreshFromDb();
                notify(`Added "${track.title}" to playlist.`);
              })
              .catch((err) => notify(`Could not add to playlist: ${formatIpcError(err)}`));
          }}
          onViewLyrics={track => {
            if (playback.currentTrack?.path !== track.path) {
              void playback.handlePlayTrack(track);
            }
            setShowLyrics(true);
          }}
        />
      )}

      {/* TOAST NOTIFICATION */}
      {notification && (
        <div style={{
          position: "fixed",
          bottom: "105px",
          right: "24px",
          zIndex: 10000,
          backgroundColor: "var(--surface-solid)",
          color: "var(--text-dark)",
          padding: "12px 18px",
          borderRadius: "14px",
          border: "1px solid var(--border)",
          boxShadow: "0 8px 24px rgba(0,0,0,0.3)",
          fontSize: "0.85rem",
          fontWeight: "600"
        }}>
          {notification}
        </div>
      )}
    </div>
  );
}
