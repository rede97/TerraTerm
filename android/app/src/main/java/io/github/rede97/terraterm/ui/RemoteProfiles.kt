// SPDX-License-Identifier: GPL-3.0-or-later
package io.github.rede97.terraterm.ui

import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import io.github.rede97.reconsole.Failure
import io.github.rede97.reconsole.ProfileKind
import io.github.rede97.reconsole.ShellProfile
import io.github.rede97.reconsole.validTemplate
import io.github.rede97.terraterm.R
import io.github.rede97.terraterm.remote.Connection

// Keep the exact snapshot and draft across rotation, but never put argument vectors in saved state.
private class ProfileManager : ViewModel() {
    var client: Connection? = null
    var draft by mutableStateOf<ProfileDraft?>(null)
    var removing by mutableStateOf<ShellProfile?>(null)
}

@Composable
internal fun RemoteProfiles(client: Connection, back: () -> Unit) {
    val activity = LocalView.current.context as ComponentActivity
    val manager = remember(activity) {
        val factory = viewModelFactory { initializer { ProfileManager() } }
        ViewModelProvider(activity, factory)[ProfileManager::class.java]
    }
    DisposableEffect(activity, client) {
        if (manager.client !== client) {
            manager.client = client
            manager.draft = null
            manager.removing = null
            client.loadCatalog()
        }
        onDispose {
            if (!activity.isChangingConfigurations) {
                manager.client = null
                manager.draft = null
                manager.removing = null
            }
        }
    }
    val list = rememberLazyListState()
    val draft = manager.draft?.takeIf { manager.client === client }
    if (draft != null) {
        ProfileEditor(client, draft) {
            if (manager.draft === draft) manager.draft = null
        }
        return
    }
    fun edit(source: ShellProfile?, original: ShellProfile? = null) {
        client.clearProfileFailure()
        manager.draft = ProfileDraft(source, original)
    }
    val saving = client.savingProfile
    val catalog = client.catalog
    val failure = client.catalogFailure
    val groups = remember(catalog) { catalog?.profiles?.groupBy { it.kind } }
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(R.string.remote_profiles), back) {
            IconButton(onClick = client::loadCatalog, enabled = !saving && (catalog != null || failure != null)) {
                Icon(Glyph.Refresh, stringResource(R.string.refresh), Modifier.size(20.dp))
            }
        }
        LazyColumn(Modifier.weight(1f), state = list, contentPadding = PagePadding,
            verticalArrangement = Arrangement.spacedBy(8.dp)) {
            when {
                failure != null -> item { FailureText(failure) }
                groups == null -> item { StatusProgress() }
                groups.isEmpty() -> item { Hint(stringResource(R.string.no_profiles)) }
                else -> {
                    for (kind in listOf(ProfileKind.Saved, ProfileKind.Login, ProfileKind.Discovered)) {
                        val profiles = groups[kind] ?: continue
                        val label = when (kind) {
                            ProfileKind.Saved -> R.string.profile_shared
                            ProfileKind.Login -> R.string.login_shell
                            ProfileKind.Discovered -> R.string.detected_shell
                        }
                        item { Box(Modifier.padding(top = 8.dp)) { Hint(stringResource(label)) } }
                        items(profiles) { profile ->
                            Group {
                                Item(Glyph.Terminal, profile.name, profile.command.first()) {
                                    val saved = kind == ProfileKind.Saved
                                    val context = androidx.compose.ui.platform.LocalContext.current
                                    Row {
                                        IconButton(enabled = !saving, modifier = Modifier.size(40.dp), onClick = {
                                            val name = if (saved) context.getString(R.string.profile_duplicate_name, profile.name)
                                                else profile.name
                                            edit(profile.copy(name = name))
                                        }) {
                                            Icon(Glyph.Copy, stringResource(R.string.profile_copy_named, profile.name), Modifier.size(18.dp))
                                        }
                                        if (saved) {
                                            IconButton(enabled = !saving, modifier = Modifier.size(40.dp),
                                                onClick = { edit(profile, profile) }) {
                                                Icon(Glyph.Edit, stringResource(R.string.profile_edit_named, profile.name), Modifier.size(18.dp))
                                            }
                                            IconButton(enabled = !saving, modifier = Modifier.size(40.dp), onClick = {
                                                client.clearProfileFailure()
                                                manager.removing = profile
                                            }) {
                                                Icon(Glyph.Trash, stringResource(R.string.profile_remove_named, profile.name),
                                                    Modifier.size(18.dp), tint = MaterialTheme.colorScheme.error)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if (catalog != null) Box(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
            PrimaryAction(stringResource(R.string.profile_add)) { edit(null) }
        }
    }
    manager.removing?.let { original ->
        RemoveProfile(client, original) {
            if (manager.removing === original) manager.removing = null
        }
    }
}

private class Argument(val id: Int, text: String) {
    var value by mutableStateOf(text)
}

private class ProfileDraft(source: ShellProfile?, val original: ShellProfile?) {
    var name by mutableStateOf(source?.name.orEmpty())
    var program by mutableStateOf(source?.command?.first().orEmpty())
    private var nextId = 0
    val arguments = mutableStateListOf<Argument>()
    var problem by mutableStateOf<Int?>(null)

    init {
        source?.command?.forEachIndexed { index, text -> if (index > 0) append(text) }
    }

    fun append(text: String) = Argument(nextId++, text).also { arguments.add(it) }

    fun replacement(): ShellProfile? {
        val command = buildList(arguments.size + 1) {
            add(program)
            for (argument in arguments) add(argument.value)
        }
        val profile = ShellProfile(name, command, ProfileKind.Saved)
        if (profile.validTemplate()) return profile
        problem = when {
            name.isEmpty() || name.trim() != name || name.codePointCount(0, name.length) > 64 ||
                name.any { it.isISOControl() } -> R.string.profile_invalid_name
            program.isBlank() || program.any { it.isISOControl() } -> R.string.profile_invalid_program
            else -> R.string.profile_invalid_template
        }
        return null
    }
}

@Composable
private fun ProfileEditor(client: Connection, draft: ProfileDraft, close: () -> Unit) {
    val original = draft.original
    val saving = client.savingProfile
    val focus = LocalFocusManager.current
    val list = rememberLazyListState()
    var pending by remember { mutableStateOf<Argument?>(null) }
    fun changed() {
        draft.problem = null
        client.clearProfileFailure()
    }
    fun back() {
        if (!client.savingProfile) {
            changed()
            close()
        }
    }
    BackHandler(onBack = ::back)
    Column(Modifier.fillMaxSize()) {
        Header(stringResource(if (original == null) R.string.profile_add else R.string.profile_edit),
            if (saving) null else ::back)
        LazyColumn(Modifier.weight(1f), state = list, contentPadding = PagePadding,
            verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                LabeledGroup(client.host.destination, RemoteTextStyle) {
                    Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Field(Glyph.Edit, R.string.profile_name, draft.name, { draft.name = it; changed() },
                            keyboard = KeyboardType.Text, enabled = !saving)
                        Field(Glyph.Terminal, R.string.profile_program, draft.program, { draft.program = it; changed() },
                            keyboard = KeyboardType.Text, last = draft.arguments.isEmpty(), enabled = !saving)
                    }
                }
            }
            item { Hint(stringResource(R.string.profile_privacy)) }
            item { Hint(stringResource(R.string.profile_arguments_help)) }
            itemsIndexed(draft.arguments, key = { _, argument -> argument.id }) { index, argument ->
                val requester = remember { FocusRequester() }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text((index + 1).toString(), Modifier.padding(horizontal = 8.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelMedium)
                    Box(Modifier.weight(1f).focusRequester(requester)) {
                        Field(Glyph.Terminal, R.string.profile_argument, argument.value,
                            { argument.value = it; changed() }, keyboard = KeyboardType.Text,
                            last = index == draft.arguments.lastIndex, enabled = !saving)
                    }
                    IconButton(enabled = !saving, modifier = Modifier.focusProperties { canFocus = false }, onClick = {
                        draft.arguments.remove(argument)
                        changed()
                    }) {
                        Icon(Glyph.Trash, stringResource(R.string.profile_remove_argument, index + 1), Modifier.size(18.dp))
                    }
                }
                if (pending === argument) LaunchedEffect(argument) {
                    requester.requestFocus()
                    pending = null
                }
            }
            item {
                TextButton(modifier = Modifier.fillMaxWidth(), enabled = !saving, onClick = {
                    // The new field replaces the add button at its previous list position.
                    list.requestScrollToItem(list.layoutInfo.totalItemsCount - 1)
                    pending = draft.append("")
                    changed()
                }) {
                    Icon(Glyph.Add, null, Modifier.size(18.dp))
                    Text(stringResource(R.string.profile_add_argument), Modifier.padding(start = 6.dp))
                }
            }
        }
        Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            val failure = client.profileFailure
            val problem = draft.problem
            when {
                saving -> StatusProgress()
                else -> {
                    if (problem != null || failure != null) Box(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
                        if (failure != null && failure != Failure.Service) FailureText(failure)
                        else Text(stringResource(problem ?: R.string.profile_rejected),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
                    }
                    PrimaryAction(stringResource(R.string.save)) {
                        focus.clearFocus()
                        changed()
                        val replacement = draft.replacement()
                        if (replacement != null) client.changeProfile(original, replacement, close)
                    }
                }
            }
        }
    }
}

@Composable
private fun RemoveProfile(client: Connection, original: ShellProfile, dismiss: () -> Unit) {
    val saving = client.savingProfile
    val failure = client.profileFailure
    AlertDialog(
        onDismissRequest = { if (!saving) dismiss() },
        title = { Text(stringResource(R.string.profile_remove)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val address = client.host.destination
                Text(addressMessage(stringResource(R.string.profile_remove_confirm, original.name, address), address))
                if (saving) StatusProgress()
                if (failure == Failure.Service) Text(stringResource(R.string.profile_rejected), color = MaterialTheme.colorScheme.error)
                else if (failure != null) FailureText(failure)
            }
        },
        dismissButton = {
            TextButton(enabled = !saving, onClick = dismiss) { Text(stringResource(R.string.cancel)) }
        },
        confirmButton = {
            TextButton(enabled = !saving && failure == null, onClick = {
                client.changeProfile(original, null, dismiss)
            }) { Text(stringResource(R.string.remove), color = MaterialTheme.colorScheme.error) }
        },
    )
}
