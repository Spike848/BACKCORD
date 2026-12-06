-- Ricorda e notifica; i promemoria restano anche dopo un riavvio.
local function load()
  return backcord.store.get("list") or {}
end

local function save(list)
  backcord.store.set("list", list)
end

local function due()
  local list, left = load(), {}
  for _, item in ipairs(list) do
    if os.time() >= item.at then
      backcord.notify("Promemoria", item.text)
    else
      table.insert(left, item)
    end
  end
  save(left)
end

backcord.every(15, due)

backcord.command("ricorda", "/ricorda 10 chiama Marco", function(args, ctx)
  local minutes = tonumber(ctx.words[1])
  local text = args:match("^%S+%s+(.+)$")
  if not minutes or not text then
    backcord.notify("Uso: /ricorda <minuti> <testo>")
    return
  end
  local list = load()
  table.insert(list, { at = os.time() + math.floor(minutes * 60), text = text })
  save(list)
  backcord.notify("Ti ricorderò tra " .. minutes .. " minuti: " .. text)
end)

backcord.command("promemoria", "Elenca i promemoria", function()
  local list = load()
  if #list == 0 then
    backcord.notify("Nessun promemoria")
    return
  end
  for _, item in ipairs(list) do
    print(os.date("%H:%M", item.at) .. "  " .. item.text)
  end
  backcord.notify(#list .. " promemoria: vedi la Console")
end)
