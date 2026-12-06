backcord.on("message", function(msg)
  if msg.author and msg.author.id ~= backcord.me() and (msg.content or ""):lower():find("ciao") then
    backcord.react(msg, "👋")
  end
end)
