-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Copyright (C) 2026 Margen67
-- To see whether the runner notices: run.py selftest. Each of these must fail, in its own way.
local live = WLLive;
live.Server("probe.pass", "gm_flatgrass", {}, function() live.Equal("one", 1, 1); end);
live.Server("probe.wrong", "gm_flatgrass", {}, function() live.Equal("one", 1, 2); end);
live.Server("probe.nothing", "gm_flatgrass", {}, function() end);
live.Server("probe.error", "gm_flatgrass", {}, function() error("on purpose"); end);
live.Client("probe.client", "gm_flatgrass", {}, function() end, function() error("on purpose"); end);
-- The runner crashes the game when this begins.
live.Server("probe.crash", "gm_flatgrass", {}, function() live.Wait(1e6); end);
live.Server("probe.hang", "gm_flatgrass", {}, function()
    while true do
        live.spins = (live.spins or 0) + 1;
    end
end);
