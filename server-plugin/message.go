package main

import (
	"crypto/sha256"
	"encoding/hex"

	"github.com/kyokomi/emoji/v2"
	"github.com/mattermost/mattermost/server/public/model"
)

func init() {
	// Otherwise it puts a space after each.
	emoji.ReplacePadding = ""
}

// notification is what Apple gets for one iPhone.
type notification struct {
	token   string
	sandbox bool
	// Apple shows only the last one with the same id.
	id string
	// Someone should hear of it now.
	urgent bool
	body   map[string]any
}

// write makes the notification for a device from the server's, or says that
// there is nothing for it. docs/notifications.md describes it.
func write(push *model.PushNotification, to device) (notification, bool) {
	aps := map[string]any{}
	about := map[string]any{"account": to.Account}
	n := notification{
		token:   to.Token,
		sandbox: to.Sandbox,
		body:    map[string]any{"aps": aps, "matty": about},
	}
	if push.Transport != model.PushTransportStandard {
		return n, false
	}
	if push.Badge >= 0 {
		aps["badge"] = push.Badge
	}
	// Without collapsed threads a reply shows in its channel.
	root := ""
	if push.IsCRTEnabled {
		root = push.RootId
	}
	switch push.Type {
	case model.PushTypeMessage:
		alert := map[string]any{"body": cut(emoji.Sprint(push.Message), 500)}
		if push.ChannelName != "" {
			alert["title"] = cut(push.ChannelName, 100)
		}
		aps["alert"] = alert
		if push.Sound != model.PushSoundNone {
			aps["sound"] = "default"
		}
		aps["thread-id"] = push.ChannelId
		if root != "" {
			aps["thread-id"] = root
		}
		about["channel"] = push.ChannelId
		about["root"] = root
		about["post"] = push.PostId
		n.urgent = true
		if push.PostId != "" {
			// Two people can share a phone, and each gets their own.
			sum := sha256.Sum256([]byte(to.Session + push.PostId))
			n.id = hex.EncodeToString(sum[:16])
		}
	case model.PushTypeClear:
		aps["content-available"] = 1
		about["read"] = true
		about["channel"] = push.ChannelId
		about["root"] = root
	case model.PushTypeUpdateBadge:
	default:
		return n, false
	}
	return n, true
}

// cut keeps a text within what an iPhone shows, and Apple's 4 KB.
func cut(text string, most int) string {
	letters := []rune(text)
	if len(letters) <= most {
		return text
	}
	return string(letters[:most-1]) + "…"
}
