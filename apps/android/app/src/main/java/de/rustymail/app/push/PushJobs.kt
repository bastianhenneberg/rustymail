package de.rustymail.app.push

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.app.job.JobWorkItem
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import de.rustymail.app.RustyMailApplication
import de.rustymail.core.CoreException
import de.rustymail.core.PushTarget
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * The work a push brings, as a job of the system: From Android 15 on an app in
 * the background has no network, a running job has. A job that fails for want
 * of a connection comes again by itself.
 *
 * Several pushes in a row are items of one job, one after the other; a new one
 * does not stop the running one.
 */
class PushJobs : JobService() {
    private val graph get() = (application as RustyMailApplication).graph
    private val running = mutableMapOf<Int, Job>()

    override fun onStartJob(params: JobParameters): Boolean {
        running[params.jobId] =
            graph.bereich.launch {
                if (params.jobId != WORK) {
                    val reached = graph.pushes.refresh()
                    jobFinished(params, !reached)
                } else {
                    workThrough(params)
                }
            }
        return true
    }

    /** The system takes the job back (no network any more, time is up): it comes again. */
    override fun onStopJob(params: JobParameters): Boolean {
        running.remove(params.jobId)?.cancel()
        return true
    }

    /** After the last item the job ends by itself (`dequeueWork`). */
    private suspend fun workThrough(params: JobParameters) {
        while (true) {
            val item = params.dequeueWork() ?: return
            if (!work(item.intent) && item.deliveryCount < ATTEMPTS) {
                jobFinished(params, true)
                return
            }
            params.completeWork(item)
        }
    }

    /** `false`: the server was not to be reached. */
    private suspend fun work(intent: Intent): Boolean =
        try {
            val accountId = intent.getStringExtra(ACCOUNT).orEmpty()
            val content = intent.getByteArrayExtra(CONTENT)
            val target = target(intent)
            if (content != null) {
                graph.pushes.received(accountId, content)
                graph.postmelder.settle()
            } else if (target != null) {
                graph.pushes.subscribe(accountId, target)
            }
            true
        } catch (error: CoreException.Unreachable) {
            Log.i("RustyMail", "Push: mail server not reached, later again", error)
            false
        } catch (error: CoreException) {
            Log.w("RustyMail", "Push: not done", error)
            graph.pushes.failed(error)
            true
        }

    private fun target(intent: Intent): PushTarget? {
        val url = intent.getStringExtra(URL)
        val p256dh = intent.getStringExtra(P256DH)
        val auth = intent.getStringExtra(AUTH)
        return if (url != null && p256dh != null && auth != null) PushTarget(url, p256dh, auth) else null
    }

    companion object {
        private const val WORK = 1
        private const val DAILY = 2
        private const val LATER = 3
        private const val ATTEMPTS = 5
        private const val DAY_MS = 24 * 60 * 60 * 1000L

        private const val ACCOUNT = "account"
        private const val CONTENT = "content"
        private const val URL = "url"
        private const val P256DH = "p256dh"
        private const val AUTH = "auth"

        fun received(
            context: Context,
            accountId: String,
            content: ByteArray,
        ) = enqueue(context, Intent().putExtra(ACCOUNT, accountId).putExtra(CONTENT, content))

        fun subscribe(
            context: Context,
            accountId: String,
            target: PushTarget,
        ) = enqueue(
            context,
            Intent()
                .putExtra(ACCOUNT, accountId)
                .putExtra(URL, target.url)
                .putExtra(P256DH, target.p256dh)
                .putExtra(AUTH, target.auth),
        )

        fun timer(context: Context) =
            object : PushTimer {
                private val scheduler = context.getSystemService(JobScheduler::class.java)

                /** Also after a restart of the phone: subscriptions run out. */
                override fun daily(on: Boolean) {
                    if (!on) {
                        scheduler.cancel(DAILY)
                    } else if (scheduler.getPendingJob(DAILY) == null) {
                        scheduler.schedule(job(context, DAILY).setPeriodic(DAY_MS).setPersisted(true).build())
                    }
                }

                override fun later(delayMs: Long) {
                    scheduler.schedule(job(context, LATER).setMinimumLatency(delayMs).build())
                }
            }

        private fun enqueue(
            context: Context,
            intent: Intent,
        ) {
            val scheduler = context.getSystemService(JobScheduler::class.java)
            val job = job(context, WORK)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) job.setExpedited(true)
            scheduler.enqueue(job.build(), JobWorkItem(intent))
        }

        private fun job(
            context: Context,
            id: Int,
        ) = JobInfo
            .Builder(id, ComponentName(context, PushJobs::class.java))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
    }
}
