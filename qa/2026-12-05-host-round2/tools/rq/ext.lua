-- Round 2 additions to the bridge: transport, several tracks, a new source for an item, sends for a sidechain,
-- master mute, track values, and the render with its time bounds. Spliced into reaper_bridge.lua by splice.py
-- (this folder's copy of the skill's bridge; the skill's own files are not touched).

local function trackAt(i)
	local t = reaper.GetTrack(0, tonumber(i))
	if not t then error("no track " .. tostring(i)) end
	return t
end

-- tracks: index, name, number of plugins, items, channels, mute, volume
function commands.tracks()
	local out = setmetatable({}, ARRAY)
	for i = 0, reaper.CountTracks(0) - 1 do
		local t = reaper.GetTrack(0, i)
		local _, name = reaper.GetSetMediaTrackInfo_String(t, "P_NAME", "", false)
		out[#out + 1] = { index = i, name = name, fx = reaper.TrackFX_GetCount(t), items = reaper.CountTrackMediaItems(t),
		                  nchan = reaper.GetMediaTrackInfo_Value(t, "I_NCHAN"), mute = reaper.GetMediaTrackInfo_Value(t, "B_MUTE"),
		                  vol = reaper.GetMediaTrackInfo_Value(t, "D_VOL") }
	end
	return { tracks = out }
end

-- a new track at the end; optional: name, nchan, path (an audio file at pos), fx (a plugin by name). It becomes the
-- track and plugin the stock commands (params, set_param, info, show, state) act on.
function commands.new_track(a)
	local idx = reaper.CountTracks(0)
	reaper.InsertTrackAtIndex(idx, true)
	local t = reaper.GetTrack(0, idx)
	if a.name then reaper.GetSetMediaTrackInfo_String(t, "P_NAME", a.name, true) end
	if a.nchan then reaper.SetMediaTrackInfo_Value(t, "I_NCHAN", tonumber(a.nchan)) end
	if a.path then
		reaper.SetOnlyTrackSelected(t)
		reaper.SetEditCurPos(tonumber(a.pos or "0"), false, false)
		reaper.InsertMedia(a.path, 0)
	end
	local f = -1
	if a.fx then
		f = reaper.TrackFX_AddByName(t, a.fx, false, -1)
		if f < 0 then error("REAPER could not instantiate '" .. a.fx .. "'") end
	end
	trackIdx, track, fx = idx, t, f
	return { index = idx, fx = f, items = reaper.CountTrackMediaItems(t) }
end

-- makes track `track` (0-based) and its plugin `fx` (0-based) the ones the stock commands act on
function commands.select(a)
	local t = trackAt(a.track)
	trackIdx, track, fx = tonumber(a.track), t, tonumber(a.fx or "0")
	return fxInfo()
end

-- the first item (or `item`) of a track now plays the file `path`, the item as long as that file
function commands.set_source(a)
	local t = trackAt(a.track)
	local item = reaper.GetTrackMediaItem(t, tonumber(a.item or "0"))
	if not item then error("no item") end
	local take = reaper.GetActiveTake(item)
	local src = reaper.PCM_Source_CreateFromFile(a.path)
	if not src then error("cannot read " .. a.path) end
	reaper.SetMediaItemTake_Source(take, src)
	local len = reaper.GetMediaSourceLength(src)
	reaper.SetMediaItemInfo_Value(item, "D_LENGTH", len)
	reaper.UpdateItemInProject(item)
	reaper.Main_OnCommand(40101, 0) -- set all media online
	return { length = len }
end

function commands.item_pos(a) -- the first item of a track moves to `pos` seconds
	local item = reaper.GetTrackMediaItem(trackAt(a.track), 0)
	if not item then error("no item") end
	reaper.SetMediaItemInfo_Value(item, "D_POSITION", tonumber(a.pos))
	reaper.UpdateItemInProject(item)
	return { pos = reaper.GetMediaItemInfo_Value(item, "D_POSITION") }
end

function commands.set_track(a) -- key as SetMediaTrackInfo_Value: B_MUTE, D_VOL, I_NCHAN, B_MAINSEND ...
	local t = trackAt(a.track)
	reaper.SetMediaTrackInfo_Value(t, a.key, tonumber(a.value))
	return { value = reaper.GetMediaTrackInfo_Value(t, a.key) }
end

function commands.master_mute(a)
	local m = reaper.GetMasterTrack(0)
	reaper.SetMediaTrackInfo_Value(m, "B_MUTE", tonumber(a.on or "1"))
	return { mute = reaper.GetMediaTrackInfo_Value(m, "B_MUTE") }
end

-- a send from track src to track dst; dstchan 2 = the destination's channels 3/4 (a sidechain)
function commands.send(a)
	local s, d = trackAt(a.src), trackAt(a.dst)
	local idx = reaper.CreateTrackSend(s, d)
	reaper.SetTrackSendInfo_Value(s, 0, idx, "I_SRCCHAN", tonumber(a.srcchan or "0"))
	reaper.SetTrackSendInfo_Value(s, 0, idx, "I_DSTCHAN", tonumber(a.dstchan or "2"))
	if a.mainoff then reaper.SetMediaTrackInfo_Value(s, "B_MAINSEND", 0) end
	return { send = idx, sends = reaper.GetTrackNumSends(s, 0) }
end

-- transport, in real time
function commands.play(a)
	reaper.SetEditCurPos(tonumber(a.pos or "0"), true, false)
	reaper.OnPlayButton()
	return { state = reaper.GetPlayState(), time = reaper.time_precise() }
end

function commands.stop()
	local pos = reaper.GetPlayPosition()
	reaper.OnStopButton()
	return { state = reaper.GetPlayState(), pos = pos, time = reaper.time_precise() }
end

function commands.playinfo()
	return { state = reaper.GetPlayState(), pos = reaper.GetPlayPosition(), pos2 = reaper.GetPlayPosition2(), time = reaper.time_precise() }
end

-- render of `start`..`stop` seconds (default 0..seconds) to <outdir or dir>/<name>.wav. Speed is whatever the project
-- carries (RENDER_1X in the project file); the render dialog closes by itself.
function commands.render2(a)
	local from, to = tonumber(a.start or "0"), tonumber(a.seconds or "4")
	reaper.GetSet_LoopTimeRange(true, false, from, to, false)
	reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 2, true)
	reaper.GetSetProjectInfo(0, "RENDER_SETTINGS", 0, true)
	reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
	reaper.GetSetProjectInfo(0, "RENDER_SRATE", tonumber(a.samplerate or "48000"), true)
	reaper.GetSetProjectInfo(0, "RENDER_TAILFLAG", 0, true)
	reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", a.format or "evaw", true)
	reaper.GetSetProjectInfo_String(0, "RENDER_FILE", a.outdir or dir, true)
	reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", a.name or "render", true)
	reaper.Main_OnCommand(40101, 0)
	local t0 = reaper.time_precise()
	reaper.Main_OnCommand(42230, 0)
	return { file = (a.outdir or dir) .. "/" .. (a.name or "render") .. ".wav", seconds_taken = reaper.time_precise() - t0 }
end

-- the project's render speed as stored in the project: reads and optionally writes the integer after RENDER_1X
function commands.fxlist()
	local out = setmetatable({}, ARRAY)
	for i = 0, reaper.CountTracks(0) - 1 do
		local t = reaper.GetTrack(0, i)
		for j = 0, reaper.TrackFX_GetCount(t) - 1 do
			local _, name = reaper.TrackFX_GetFXName(t, j, "")
			out[#out + 1] = { track = i, fx = j, name = name, pdc = select(2, reaper.TrackFX_GetNamedConfigParm(t, j, "pdc")) }
		end
	end
	return { fx = out }
end

function commands.new_project()
	reaper.Main_OnCommand(40023, 0) -- File: New project
	track, fx, trackIdx = nil, -1, -1
	return { tracks = reaper.CountTracks(0) }
end

function commands.version()
	return { version = reaper.GetAppVersion(), resource = reaper.GetResourcePath(), os = reaper.GetOS() }
end

-- opens a project; optionally makes track/fx the ones the stock commands act on; says how long the open took
function commands.open2(a)
	local t0 = reaper.time_precise()
	reaper.Main_openProject("noprompt:" .. a.path)
	local dt = reaper.time_precise() - t0
	if a.track then
		trackIdx, track, fx = tonumber(a.track), reaper.GetTrack(0, tonumber(a.track)), tonumber(a.fx or "0")
	end
	return { seconds = dt, tracks = reaper.CountTracks(0) }
end

-- the audio device as REAPER has it; init=1 asks REAPER to (re)start it
function commands.audio(a)
	local out = { running = reaper.Audio_IsRunning() }
	for _, k in ipairs({ "MODE", "IDENT_IN", "IDENT_OUT", "BSIZE", "SRATE", "INPUTLATENCY", "OUTPUTLATENCY" }) do
		local ok, v = reaper.GetAudioDeviceInfo(k, "")
		out[k] = ok and v or "(none)"
	end
	if a.init == "1" then
		reaper.Audio_Init()
		out.running_after = reaper.Audio_IsRunning()
	end
	return out
end

-- ===== step 2 (real time): changes to a track while the transport or a render runs =====
-- a string track value (P_NAME ...), like set_track for numbers
function commands.set_track_str(a)
	local t = trackAt(a.track)
	local ok, v = reaper.GetSetMediaTrackInfo_String(t, a.key, a.value, true)
	return { ok = ok and 1 or 0, value = v }
end

-- one change to track `track` every `every` runs of the script loop (a few ms apart; about 30 a second), n times, from the
-- script loop itself, so it keeps going while a command that blocks the bridge (a render) runs, if REAPER runs defers there.
-- mode: name (P_NAME), color (I_CUSTOMCOLOR), save (Main_SaveProject of the saved project), undo (an undo point).
local hammer = nil
function commands.hammer(a)
	local t = trackAt(a.track or "0")
	local h = { n = tonumber(a.n), done = 0, every = tonumber(a.every or "1"), tick = 0, mode = a.mode or "name", started = reaper.time_precise(), stamps = {} }
	hammer = h
	local function step()
		if h ~= hammer or h.done >= h.n then h.ended = h.ended or reaper.time_precise() return end
		h.tick = h.tick + 1
		if h.tick % h.every == 0 then
			h.done = h.done + 1
			if h.mode == "name" then
				reaper.GetSetMediaTrackInfo_String(t, "P_NAME", "tr" .. h.done, true)
			elseif h.mode == "color" then
				reaper.SetMediaTrackInfo_Value(t, "I_CUSTOMCOLOR", 0x1000000 | ((h.done * 40503) % 0xFFFFFF))
			elseif h.mode == "save" then
				reaper.Main_SaveProject(0, false)
			elseif h.mode == "undo" then
				reaper.Undo_OnStateChange("hammer " .. h.done)
			end
		end
		reaper.defer(step)
	end
	reaper.defer(step)
	return { started = h.n, mode = h.mode }
end

function commands.hammer_status()
	if not hammer then return { done = 0, running = 0 } end
	return { done = hammer.done, n = hammer.n, running = hammer.ended == nil and 1 or 0, seconds = (hammer.ended or reaper.time_precise()) - hammer.started }
end

function commands.hammer_stop()
	if hammer then hammer.ended = hammer.ended or reaper.time_precise() end
	hammer = nil
	return { stopped = 1 }
end

-- ===== real-time output recording (2026-12-07) =====
-- a track that records the OUTPUT of track 0 (through a receive at `gain`, so overs of 0 dBFS cannot clip in the file)
function commands.rec_setup(a)
	reaper.GetSetProjectInfo_String(0, "RECORD_PATH", a.dir, true)
	reaper.GetSetProjectInfo_String(0, "RECORD_FORMAT", a.format, true)
	local idx = reaper.CountTracks(0)
	reaper.InsertTrackAtIndex(idx, true)
	local t = reaper.GetTrack(0, idx)
	local s = reaper.CreateTrackSend(trackAt(0), t)
	reaper.SetTrackSendInfo_Value(trackAt(0), 0, s, "D_VOL", tonumber(a.gain))
	reaper.SetMediaTrackInfo_Value(t, "B_MAINSEND", 0)
	reaper.SetMediaTrackInfo_Value(t, "I_RECMODE", 3) -- stereo output, latency compensated
	reaper.SetMediaTrackInfo_Value(t, "I_RECMON", 0)
	reaper.SetMediaTrackInfo_Value(t, "I_RECARM", 1)
	return { index = idx }
end

function commands.record(a)
	reaper.SetEditCurPos(0, true, false)
	reaper.Main_OnCommand(1013, 0) -- Transport: Record
	return { state = reaper.GetPlayState() }
end

-- stops; names the recorded file of track `track`, then removes its items (the next take starts clean)
function commands.rec_stop(a)
	local t = trackAt(a.track)
	local pos = reaper.GetPlayPosition()
	reaper.Main_OnCommand(1016, 0) -- Transport: Stop
	local n = reaper.CountTrackMediaItems(t)
	if n < 1 then error("nothing was recorded") end
	local item = reaper.GetTrackMediaItem(t, n - 1)
	local src = reaper.GetMediaItemTake_Source(reaper.GetActiveTake(item))
	local out = { file = reaper.GetMediaSourceFileName(src, ""), pos = pos, items = n,
	              start = reaper.GetMediaItemInfo_Value(item, "D_POSITION") }
	for i = n - 1, 0, -1 do reaper.DeleteTrackMediaItem(t, reaper.GetTrackMediaItem(t, i)) end
	return out
end

-- positive control for the recording: after `after` seconds the host bypasses track 0 plugin 0 for one run of the script loop
function commands.blip(a)
	local t, t0, off = trackAt(0), reaper.time_precise(), false
	local function step()
		if off then reaper.TrackFX_SetEnabled(t, 0, true) return end
		if reaper.time_precise() - t0 >= tonumber(a.after) then reaper.TrackFX_SetEnabled(t, 0, false) off = true end
		reaper.defer(step)
	end
	reaper.defer(step)
	return { after = tonumber(a.after) }
end
