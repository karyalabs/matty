package main

import (
	"bytes"
	"encoding/json"
	"io"
	"mime/multipart"
	"net"
	"net/http"
	"os"
	"strings"
	"testing"
	"time"
)

// person is someone signed in to the real server.
type person struct {
	id, session string
}

// request asks the real server for something, and fails unless it does it.
func (p person) request(t *testing.T, method, path, kind string, body []byte, into any) http.Header {
	t.Helper()
	r, err := http.NewRequestWithContext(t.Context(), method, os.Getenv("MATTY_LIVE_SERVER")+path, bytes.NewReader(body))
	if err != nil {
		t.Fatal(err)
	}
	r.Header.Set("Content-Type", kind)
	r.Header.Set("Authorization", "Bearer "+p.session)
	response, err := http.DefaultClient.Do(r)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	answer, _ := io.ReadAll(response.Body)
	if response.StatusCode >= 300 {
		t.Fatalf("%s %s: %d %s", method, path, response.StatusCode, answer)
	}
	if into != nil {
		if err := json.Unmarshal(answer, into); err != nil {
			t.Fatalf("%s %s: %v in %s", method, path, err, answer)
		}
	}
	return response.Header
}

func (p person) json(t *testing.T, method, path string, body, into any) http.Header {
	t.Helper()
	text, err := json.Marshal(body)
	if err != nil {
		t.Fatal(err)
	}
	return p.request(t, method, path, "application/json", text, into)
}

func signIn(t *testing.T, name string) person {
	t.Helper()
	var user struct{ ID string }
	header := person{}.json(t, "POST", "/api/v4/users/login",
		map[string]string{"login_id": name, "password": "Password1!"}, &user)
	return person{user.ID, header.Get("Token")}
}

// TestLive is `scripts/server-plugin live`: the built plugin in a new
// Mattermost server, which decides what notifies.
func TestLive(t *testing.T) {
	if os.Getenv("MATTY_LIVE_SERVER") == "" {
		t.Skip("scripts/server-plugin live runs it")
	}
	key, text := newKey(t)
	fake := startApple(t, &key.PublicKey)
	listener, err := net.Listen("tcp", ":8099")
	if err != nil {
		t.Fatal(err)
	}
	fake.Listener.Close()
	fake.Listener = listener
	fake.Start()
	defer fake.Close()

	// The first one is the admin.
	for _, name := range []string{"ada", "cyd"} {
		person{}.json(t, "POST", "/api/v4/users",
			map[string]string{"username": name, "email": name + "@example.com", "password": "Password1!"}, nil)
	}
	ada, tablet, cyd := signIn(t, "ada"), signIn(t, "ada"), signIn(t, "cyd")
	type object = map[string]any
	var team, channel, other struct{ ID string }
	ada.json(t, "POST", "/api/v4/teams", object{"name": "team", "display_name": "Team", "type": "O"}, &team)
	ada.json(t, "POST", "/api/v4/teams/"+team.ID+"/members", object{"team_id": team.ID, "user_id": cyd.id}, nil)
	ada.json(t, "GET", "/api/v4/teams/"+team.ID+"/channels/name/town-square", nil, &channel)
	ada.json(t, "GET", "/api/v4/teams/"+team.ID+"/channels/name/off-topic", nil, &other)

	var file bytes.Buffer
	form := multipart.NewWriter(&file)
	part, _ := form.CreateFormFile("plugin", "plugin.tar.gz")
	bundle, err := os.ReadFile(os.Getenv("MATTY_LIVE_PLUGIN"))
	if err != nil {
		t.Fatal(err)
	}
	_, _ = part.Write(bundle)
	form.Close()
	ada.request(t, "POST", "/api/v4/plugins", form.FormDataContentType(), file.Bytes(), nil)
	ada.json(t, "POST", "/api/v4/plugins/dev.karyalabs.matty/enable", nil, nil)

	const plugin = "/plugins/dev.karyalabs.matty/api/v1/"
	type status struct {
		Ready   bool
		Problem string
	}
	until := func(who person, want status) {
		t.Helper()
		var got status
		for range 60 {
			if who.json(t, "GET", plugin+"status", nil, &got); got.Ready == want.Ready && strings.Contains(got.Problem, want.Problem) {
				return
			}
			got = status{}
			time.Sleep(500 * time.Millisecond)
		}
		t.Fatalf("%+v, not %+v", got, want)
	}
	until(ada, status{Problem: "missing in the plugin's settings"})
	ada.json(t, "PUT", "/api/v4/config/patch", object{
		// Any but Mattermost's own, which needs a license.
		"EmailSettings": object{"SendPushNotifications": true, "PushNotificationServer": "http://localhost:9", "PushNotificationContents": "full"},
		"PluginSettings": object{"Plugins": object{"dev.karyalabs.matty": object{
			"applekey": text, "applekeyid": "KEY", "appleteamid": "TEAM", "appid": "dev.karyalabs.matty",
		}}},
	}, nil)
	until(ada, status{Ready: true})
	until(cyd, status{Ready: true})
	// The key does not come back out.
	var config object
	ada.json(t, "GET", "/api/v4/config", nil, &config)
	if settings, _ := json.Marshal(config["PluginSettings"]); bytes.Contains(settings, []byte("PRIVATE")) {
		t.Log("this version of the server shows the key to its admins")
	}

	ada.json(t, "PUT", "/api/v4/users/"+ada.id+"/patch", object{"notify_props": object{
		"push": "mention", "push_status": "online", "desktop": "mention", "email": "false",
		"mention_keys": "", "first_name": "false", "channel": "true", "comments": "never",
	}}, nil)
	ada.json(t, "PUT", plugin+"device", object{"token": one, "sandbox": true, "account": "phone"}, nil)
	tablet.json(t, "PUT", plugin+"device", object{"token": two, "sandbox": false, "account": "tablet"}, nil)

	say := func(channel, text string) (post struct{ ID string }) {
		t.Helper()
		cyd.json(t, "POST", "/api/v4/posts", object{"channel_id": channel, "message": text}, &post)
		return post
	}
	// Both phones, in any order.
	both := func() map[string]arrival {
		t.Helper()
		got := map[string]arrival{}
		for range 2 {
			a := next(t, fake)
			got[a.token] = a
		}
		return got
	}
	say(channel.ID, "Not for anyone")
	post := say(channel.ID, "@ada Shall we call them? :tada:")
	arrived := both()
	for token, account := range map[string]string{one: "phone", two: "tablet"} {
		same(t, arrived[token].body, `{
			"aps": {
				"alert": {"title": "Town Square", "body": "@cyd: @ada Shall we call them? 🎉"},
				"sound": "default", "badge": 1, "thread-id": "`+channel.ID+`"
			},
			"matty": {"account": "`+account+`", "channel": "`+channel.ID+`", "root": "", "post": "`+post.ID+`"}
		}`)
	}

	ada.json(t, "POST", "/api/v4/channels/members/me/view", object{"channel_id": channel.ID}, nil)
	for _, got := range both() {
		if about := got.body["matty"].(object); about["read"] != true || about["channel"] != channel.ID {
			t.Fatal(got)
		}
	}

	// Signing out ends it for that phone only. The server is quiet about the
	// channel that was just read, so this is in another.
	ada.json(t, "POST", "/api/v4/users/logout", nil, nil)
	say(other.ID, "@ada Are you there?")
	if got := next(t, fake); got.token != two {
		t.Fatal(got)
	}
	select {
	case got := <-fake.arrived:
		t.Fatal("sent to a phone that was signed out: ", got)
	case <-time.After(3 * time.Second):
	}
}
