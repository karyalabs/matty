package main

import (
	"cmp"
	"crypto/sha256"
	"encoding/hex"
	"regexp"
	"strings"

	"github.com/kyokomi/emoji/v2"
	"github.com/mattermost/mattermost/server/public/model"
	"github.com/mattermost/mattermost/server/public/plugin"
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

// note is what the server wants a user's phones to know.
type note struct {
	// A message, that a conversation was read elsewhere, or only how many
	// wait.
	kind    string
	channel string
	// Empty unless the message shows in a thread of its own.
	root, post string
	// The message an answer goes under.
	reply       string
	title, body string
	sound       bool
	// Below zero when the server does not say.
	badge int
	// What lets the phone fetch the title and the body, which are left out
	// then.
	fetch string
}

const (
	noteMessage = "message"
	noteClear   = "clear"
	noteBadge   = "badge"
)

// read takes what counts from the server's notification, or says that there
// is nothing for a phone. docs/notifications.md describes what goes out.
func read(push *model.PushNotification) (note, bool) {
	n := note{channel: push.ChannelId, badge: push.Badge}
	if push.Transport != model.PushTransportStandard {
		return n, false
	}
	// Without collapsed threads a reply shows in its channel.
	if push.IsCRTEnabled {
		n.root = push.RootId
	}
	switch push.Type {
	case model.PushTypeMessage:
		n.kind = noteMessage
		n.post = push.PostId
		n.reply = cmp.Or(push.RootId, push.PostId)
		n.title = cut(push.ChannelName, 100)
		n.body = cut(emoji.Sprint(push.Message), 500)
		n.sound = push.Sound != model.PushSoundNone
	case model.PushTypeClear:
		n.kind = noteClear
	case model.PushTypeUpdateBadge:
		n.kind = noteBadge
		n.channel, n.root = "", ""
	default:
		return n, false
	}
	return n, true
}

// whole is the note with the channel's name and the message's words, read
// from the server. It is for a server that keeps both out of its
// notifications (EmailSettings.PushNotificationContents is "id_loaded") and
// lets the official app fetch them, and for a phone that fetches them itself.
// Only a sealed note may carry them: nobody on the way reads it. On the way
// straight to Apple the note stays as the server made it, since the admin
// chose that Apple learns nothing.
//
// contents is that setting of the server. With one of the two that leave the
// message out, so does this.
func (n note) whole(api plugin.API, id, contents string) (note, error) {
	post, err := api.GetPost(id)
	if err != nil {
		return n, err
	}
	channel, err := api.GetChannel(post.ChannelId)
	if err != nil {
		return n, err
	}
	sender, err := api.GetUser(post.UserId)
	if err != nil {
		return n, err
	}
	format, overrides := model.ShowUsername, false
	if config := api.GetConfig(); config != nil {
		format = cmp.Or(deref(config.TeamSettings.TeammateNameDisplay), format)
		overrides = deref(config.ServiceSettings.EnablePostUsernameOverride)
	}
	name := sender.GetDisplayName(format)
	if as, ok := post.GetProp(model.PostPropsOverrideUsername).(string); ok && as != "" && overrides {
		name = as
	}
	direct := channel.Type == model.ChannelTypeDirect
	text := model.ClearMentionTags(unmarked(post.Message))
	for _, attachment := range post.Attachments() {
		if attachment.Fallback != "" {
			text += "\n" + attachment.Fallback
		}
	}
	text = strings.TrimSpace(text)
	isGeneric := contents == model.GenericNotification || contents == model.GenericNoChannelNotification
	switch {
	case isGeneric:
		text = name + " posted a message"
	case text == "" && direct:
		text = "Attached a file"
	case text == "":
		text = name + " attached a file"
	case !direct:
		text = name + ": " + text
	}
	n.title = cut(channel.DisplayName, 100)
	switch {
	case direct:
		n.title = cut(name, 100)
	case contents == model.GenericNoChannelNotification:
		n.title = ""
	}
	n.body = cut(emoji.Sprint(text), 500)
	n.channel, n.post = post.ChannelId, post.Id
	return n, nil
}

func deref[T any](value *T) T {
	if value == nil {
		var none T
		return none
	}
	return *value
}

var (
	fences = regexp.MustCompile("(?m)^\\s*(```|~~~).*$\\n?")
	// An image or a link, down to its words.
	links = regexp.MustCompile(`!?\[([^\]]*)\]\([^)\s]*(?:\s+"[^"]*")?\)`)
	// What opens a heading or a quote.
	opens = regexp.MustCompile(`(?m)^\s{0,3}(?:#{1,6}\s+|>\s?)`)
	marks = regexp.MustCompile("\\*\\*|__|~~|`")
)

// unmarked is a message without the commonest Markdown, close to what the
// server puts in its own notifications. It does not parse: what it misses
// shows as it was written.
func unmarked(text string) string {
	text = fences.ReplaceAllString(text, "")
	text = links.ReplaceAllString(text, "$1")
	text = opens.ReplaceAllString(text, "")
	return marks.ReplaceAllString(text, "")
}

// id is the same for a message however often it is sent to a phone. Two
// people can share a phone, and each gets their own.
func (n note) id(to device) string {
	if n.kind != noteMessage || n.post == "" {
		return ""
	}
	sum := sha256.Sum256([]byte(to.Session + n.post))
	return hex.EncodeToString(sum[:16])
}

// plain is the note as Apple shows it, for an app that the admin's own key
// sends to.
func (n note) plain(to device) notification {
	aps := map[string]any{}
	about := map[string]any{"account": to.Account}
	if n.badge >= 0 {
		aps["badge"] = n.badge
	}
	switch n.kind {
	case noteMessage:
		alert := map[string]any{"body": n.body}
		if n.title != "" {
			alert["title"] = n.title
		}
		aps["alert"] = alert
		if n.sound {
			aps["sound"] = "default"
		}
		aps["thread-id"] = cmp.Or(n.root, n.channel)
		about["channel"] = n.channel
		about["root"] = n.root
		about["post"] = n.post
	case noteClear:
		aps["content-available"] = 1
		about["read"] = true
		about["channel"] = n.channel
		about["root"] = n.root
	}
	return notification{
		token:   to.Token,
		sandbox: to.Sandbox,
		id:      n.id(to),
		urgent:  n.kind == noteMessage,
		body:    map[string]any{"aps": aps, "matty": about},
	}
}

// cut keeps a text within what an iPhone shows, and Apple's 4 KB.
func cut(text string, most int) string {
	letters := []rune(text)
	if len(letters) <= most {
		return text
	}
	return string(letters[:most-1]) + "…"
}
