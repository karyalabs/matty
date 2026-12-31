## What a screen reader says of messages (spoken.rs)

# The list of a channel's messages.
spoken-messages-in = Messages in { $channel }
spoken-thread-in = Thread in { $channel }
# In a message's description, between commas.
spoken-files = { $count ->
        [one] 1 file: { $names }
       *[other] { $count } files: { $names }
    }
spoken-reactions = { $count ->
        [one] 1 reaction
       *[other] { $count } reactions
    }
# Read out as messages arrive.
spoken-new-message = { $author }: { $words }
# A message with no words, such as one with only a file.
spoken-new-wordless = New message from { $author }
spoken-new-messages = { $count } new messages
