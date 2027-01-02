-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- What the tests are made with. They run one after another, each as a coroutine; the server leads, and a client
-- test has a part that the server runs first. Nothing is judged here: what is measured goes to a log, with what
-- the runner should compare it with.
---@diagnostic disable: await-in-sync -- the tests are coroutines, and none is an "async" function
WLLive = {
    tests = {}
};

local live = WLLive;
---@type {tests: string[], rounds: number, seed: number, convars: table<string, string[]>}
local request = assert(util.JSONToTable(file.Read("wl_live/request.json", "DATA") or ""));
live.request = request;
local current = {};
--- In the air over the ground of gm_flatgrass.
live.Air = Vector(3000, 3000, -12000);
live.Crate = "models/props_junk/wood_crate001a.mdl";
--- In a volume that is there before the guest joins.
live.Early = live.Air + Vector(0, -4000, 0);
local function plain(value)
    -- JSON has neither nan nor inf.
    if isnumber(value) and (value ~= value or math.abs(value) == math.huge) or not (isnumber(value) or isbool(value) or istable(value)) then return tostring(value); end
    return value;
end

-- A table, as large as it may get.
local function send(record)
    local data = util.Compress(util.TableToJSON(record)) or "";
    net.WriteUInt(#data, 16);
    net.WriteData(data);
end

local function receive()
    return util.JSONToTable(util.Decompress(net.ReadData(net.ReadUInt(16))) or "") or {};
end

-- The guest has a game folder of its own, so its server writes for it.
local function isGuest()
    return CLIENT and IsValid(LocalPlayer()) and LocalPlayer():EntIndex() ~= 1;
end

local function write(kind, record)
    record.kind, record.test, record.round = kind, current.name, current.round;
    if isGuest() then
        net.Start("wl_live_guest");
        send(record);
        net.SendToServer();
        return;
    end

    file.Append("wl_live/log.txt", util.TableToJSON(record) .. "\n");
end

live.Write = write;
--- Registers a test: `run` on the server. `map` is the one it needs, and `covers` names what it would notice a
--- fault in, as the coverage list does. run.py reads these lines from the source too.
function live.Server(name, map, covers, run)
    live.tests[name] = {
        map = map,
        covers = covers,
        server = run
    };
end

--- The same for the client; `setup` runs on the server before.
function live.Client(name, map, covers, setup, run)
    live.tests[name] = {
        map = map,
        covers = covers,
        server = setup,
        client = run
    };
end

--- One with a second player, in a game that joined over the network. `run` gets both on the server, and starts `client`
--- with live.Clients. The guest has no client module in those whose name begins with multi.bare.
function live.Duo(name, map, covers, run, client)
    live.tests[name] = {
        map = map,
        covers = covers,
        server = function() run(Entity(1), Entity(2)); end,
        client = client,
        duo = true
    };
end

local function check(op, name, got, want, tolerance)
    write("check", {
        op = op,
        name = name,
        got = plain(got),
        want = plain(want),
        tolerance = tolerance,
        after = current.over
    });
end

function live.Equal(name, got, want)
    check("equal", name, got, want);
end

function live.Near(name, got, want, tolerance)
    check("near", name, got, want, tolerance);
end

function live.Above(name, got, want)
    check("above", name, got, want);
end

function live.Below(name, got, want)
    check("below", name, got, want);
end

--- The same measurement with two values of an option: they must be further apart than `tolerance`.
function live.Effect(name, got, other, tolerance)
    check("effect", name, got, other, tolerance);
end

--- Waits this many ticks (on the client: frames).
function live.Wait(ticks)
    for _ = 1, ticks or 1 do
        coroutine.yield();
    end
end

--- Waits this long by the game's clock, where the frames do not tell: with two players.
function live.Seconds(seconds)
    local till = CurTime() + seconds;
    while CurTime() < till do
        coroutine.yield();
    end
end

--- A random number that is the same again for the same seed and test.
function live.Random(min, max)
    current.draws = current.draws + 1;
    return util.SharedRandom(current.name, min, max, request.seed * 1000 + current.draws);
end

function live.Median(values)
    table.sort(values);
    local middle = math.floor(#values / 2);
    return #values % 2 == 1 and values[middle + 1] or (values[middle] + values[middle + 1]) / 2;
end

-- A coroutine that is resumed by `hook` until it ends; then `done` is called.
local function start(event, run, done)
    local co = coroutine.create(run);
    hook.Add(event, "wl_live_step", function()
        local ok, err = coroutine.resume(co);
        if not ok then
            write("error", {
                text = tostring(err)
            });
        end

        if coroutine.status(co) == "dead" then
            hook.Remove(event, "wl_live_step");
            done();
        end
    end);
end

hook.Add("OnLuaError", "wl_live", function(err)
    write("error", {
        text = (SERVER and "server: " or "client: ") .. tostring(err)
    });
end);

local function names(from)
    local found = {};
    for name in pairs(from or {}) do
        found[#found + 1] = tostring(name);
    end
    return found;
end

if CLIENT then
    local changed = {};
    --- Sets a convar for the rest of the test.
    function live.Set(name, value)
        local convar = GetConVar(name);
        local before = convar:GetString();
        convar:SetString(value); -- an error if it is the engine's
        if changed[name] == nil then changed[name] = before; end
    end

    --- Tells the server something, for what live.Clients returns there.
    function live.Tell(what)
        net.Start("wl_live_tell");
        send({what});
        net.SendToServer();
    end

    net.Receive("wl_live", function()
        current = {
            name = net.ReadString(),
            round = net.ReadUInt(8),
            draws = 0
        };

        start("Think", live.tests[current.name].client, function()
            for name, value in pairs(changed) do
                GetConVar(name):SetString(value);
            end

            changed = {};
            live.Draw();
            net.Start("wl_live");
            net.SendToServer();
        end);
    end);

    hook.Add("InitPostEntity", "wl_live", function()
        local convars = {};
        for name in pairs(weapons.GetStored("gmod_tool").Tool.waterleveler.ClientConVar) do
            convars[#convars + 1] = "waterleveler_" .. name;
        end

        live.convars = convars;
        local settings = {};
        for _, name in ipairs({"sv_cheats", "host_framerate", "mat_vsync", "fps_max", "r_drawviewmodel"}) do
            local convar = GetConVar(name);
            settings[name] = convar and convar:GetString() or "unknown";
        end

        local found = {
            clientConvars = convars,
            clientModule = names(waterlevelercore),
            settings = settings,
            dxLevel = render.GetDXLevel()
        };

        write("inventory", isGuest() and {
            guest = found
        } or found);

        net.Start("wl_live");
        net.SendToServer();
    end);
    return;
end

util.AddNetworkString("wl_live");
util.AddNetworkString("wl_live_guest");
util.AddNetworkString("wl_live_tell");
net.Receive("wl_live_guest", function() file.Append("wl_live/log.txt", util.TableToJSON(receive()) .. "\n"); end);
local made = {};
-- Props of a test do not disturb each other.
hook.Add("ShouldCollide", "wl_live", function(a, b) if a:GetCustomCollisionCheck() and b:GetCustomCollisionCheck() and a:GetClass() == "prop_physics" and b:GetClass() == "prop_physics" then return false; end end);
--- An entity that is gone after the test.
---@param entity Entity
---@return Entity
function live.Keep(entity)
    made[#made + 1] = entity;
    return entity;
end

function live.Prop(pos, ang, model)
    local prop = live.Keep(ents.Create("prop_physics"));
    prop:SetModel(model or live.Crate);
    prop:SetPos(pos);
    prop:SetAngles(ang or Angle());
    prop:SetCustomCollisionCheck(true); -- before it touches anything: changed later, it crashes the game
    prop:Spawn();
    prop:Activate();
    return prop;
end

--- The entity of a volume that WLWater's functions made; an error if they did not.
---@param id number?
---@param err string?
---@param entity Entity?
---@return Entity
function live.Made(id, err, entity)
    return id and entity or error(err);
end

--- A volume, by the corners of a box.
---@param mins Vector
---@param maxs Vector
---@param opts table?
---@return Entity
function live.Box(mins, maxs, opts)
    return live.Made(WLWater.Spawn(nil, mins, maxs, opts));
end

--- The player, unhurt and not falling.
function live.Player()
    local ply = player.GetAll()[1];
    ply:GodEnable();
    ply:SelectWeapon("weapon_crowbar"); -- the physics gun glows, also with r_drawviewmodel 0
    ply:SetMoveType(MOVETYPE_NOCLIP);
    return ply;
end

function live.Move(ply, pos, ang)
    ply:SetPos(pos);
    ply:SetLocalVelocity(Vector()); -- SetVelocity would add to it
    if ang then ply:SetEyeAngles(ang); end
end

local pools = {};
--- Water of the map: a point on a surface that has at least `depth` units of water below and around it.
function live.Pool(depth)
    if pools[depth] then return pools[depth]; end
    for x = -8000, 8000, 128 do
        for y = -8000, 8000, 128 do
            -- Only water stops it, not the world.
            local tr = util.TraceLine({
                start = Vector(x, y, 4000),
                endpos = Vector(x, y, -4000),
                mask = CONTENTS_WATER
            });

            local good = tr.Hit and not tr.StartSolid;
            for corner = 0, 3 do
                local side = Vector(bit.band(corner, 1) * 128 - 64, bit.band(corner, 2) * 64 - 64, 0);
                -- Down to there nothing but water, and nothing above it.
                good = good and bit.band(util.PointContents(tr.HitPos + side - Vector(0, 0, 1)), CONTENTS_WATER) ~= 0;
                good = good and not util.TraceLine({
                    start = tr.HitPos + side + Vector(0, 0, 200),
                    endpos = tr.HitPos + side - Vector(0, 0, depth),
                    mask = MASK_SOLID_BRUSHONLY
                }).Hit;
            end

            if good then
                pools[depth] = tr.HitPos;
                return tr.HitPos;
            end
        end
    end

    error("no water on this map");
end

local function rest(ply)
    ply:SetMoveType(MOVETYPE_NOCLIP);
    live.Move(ply, live.Air + Vector(0, 6000 + ply:EntIndex() * 100, 0), Angle()); -- out of the way
end

local function cleanUp()
    for _, entity in ipairs(made) do
        if IsValid(entity) then entity:Remove(); end
    end

    made = {};
    live.Player();
    for _, ply in player.Iterator() do
        rest(ply);
    end

    for _, entity in ipairs(ents.FindByClass("wl_fluid")) do
        entity:Remove();
    end

    live.Wait(5);
    -- Nothing may be left of a test. That alone is no measurement.
    current.over = true;
    live.Equal("volumes left", waterleveler.VolumeCount(), 0);
    live.Equal("brushes left", waterleveler.BrushCount(), 0);
    live.Equal("fluids left", waterleveler.FluidCount(), 0);
    waterleveler.ClearVolumes(); -- the next test is not to fail for it
end

local done, told = {}, {};
net.Receive("wl_live_tell", function(_, ply) table.insert(told[ply], receive()[1]); end);
--- Runs the test's client part for these players, at the same time.
---@param players Player[]
---@return table<Player, any[]> what each of them told
function live.Clients(players)
    done, told = {}, {};
    for _, ply in ipairs(players) do
        told[ply] = {};
        net.Start("wl_live");
        net.WriteString(current.name);
        net.WriteUInt(current.round, 8);
        net.Send(ply);
    end

    for _, ply in ipairs(players) do
        while not done[ply] do
            coroutine.yield();
        end
    end
    return told;
end

local function all()
    write("inventory", {
        module = names(waterlevelercore),
        library = names(waterleveler),
        script = names(WLWater),
        shapes = WLWater and WLWater.Shapes
    });

    live.Player();
    for _, ply in player.Iterator() do
        ply:GodEnable();
        rest(ply);
    end

    live.Wait(66);
    for round = 1, request.rounds do
        for _, name in ipairs(request.tests) do
            local test = live.tests[name];
            current = {
                name = name,
                round = round,
                draws = 0
            };

            write("begin", {});
            local co = coroutine.create(function()
                test.server();
                if test.client and not test.duo then live.Clients(player.GetHumans()); end
            end);

            for _, part in ipairs({co, coroutine.create(cleanUp)}) do
                while coroutine.status(part) ~= "dead" do
                    local ok, err = coroutine.resume(part);
                    if not ok then
                        write("error", {
                            text = tostring(err)
                        });
                    end

                    coroutine.yield();
                end
            end

            write("end", {});
        end
    end

    current = {};
end

local began, joined = false, 0;
net.Receive("wl_live", function(_, ply)
    done[ply] = true;
    joined = joined + 1;
    if began or joined < game.MaxPlayers() then return; end
    began = true;
    -- The runner closes the game then.
    start("Tick", all, function() write("finish", {}); end);
end);

local nextBeat = 0;
hook.Add("Think", "wl_live_beat", function()
    if SysTime() < nextBeat then return; end
    nextBeat = SysTime() + 1;
    file.Write("wl_live/beat.txt", "");
end);

if not game.SinglePlayer() then hook.Add("InitPostEntity", "wl_live", function() live.Box(live.Early - Vector(50, 50, 50), live.Early + Vector(50, 50, 50)); end); end
